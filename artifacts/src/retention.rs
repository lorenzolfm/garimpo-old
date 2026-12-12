pub const DEFAULT_LOG_RETENTION_DAYS: u64 = 30;
pub const DEFAULT_REPORT_RETENTION_DAYS: u64 = 90;
pub const DEFAULT_REPORT_MIN_KEEP_PER_GROUP: u32 = 20;

const SECONDS_PER_DAY: u64 = 86_400;

const _: () = assert!(DEFAULT_LOG_RETENTION_DAYS > 0);
const _: () = assert!(DEFAULT_REPORT_RETENTION_DAYS >= DEFAULT_LOG_RETENTION_DAYS);
const _: () = assert!(u32::BITS <= usize::BITS);

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum ArtifactKind {
    Corpus,
    Crash { acknowledged_at: Option<time::OffsetDateTime> },
    MutationReport { group_key: String },
    Log,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArtifactRecord {
    pub path: crate::layout::RelativePath,
    pub kind: ArtifactKind,
    pub created_at: time::OffsetDateTime,
    pub size_bytes: u64,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RetentionPolicy {
    pub log_max_age: std::time::Duration,
    pub report_max_age: std::time::Duration,
    pub report_min_keep_per_group: u32,
    pub acknowledged_crash_max_age: Option<std::time::Duration>,
    pub max_total_bytes: Option<u64>,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            log_max_age: std::time::Duration::from_secs(
                DEFAULT_LOG_RETENTION_DAYS * SECONDS_PER_DAY,
            ),
            report_max_age: std::time::Duration::from_secs(
                DEFAULT_REPORT_RETENTION_DAYS * SECONDS_PER_DAY,
            ),
            report_min_keep_per_group: DEFAULT_REPORT_MIN_KEEP_PER_GROUP,
            acknowledged_crash_max_age: None,
            max_total_bytes: None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum PruneReason {
    Expired,
    StorageBudgetExceeded,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PruneCandidate {
    pub path: crate::layout::RelativePath,
    pub size_bytes: u64,
    pub reason: PruneReason,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RetentionPlan {
    pub prune: Vec<PruneCandidate>,
    pub reclaimed_bytes: u64,
    pub kept_bytes: u64,
}

impl RetentionPlan {
    #[must_use]
    pub fn paths(&self) -> Vec<&crate::layout::RelativePath> {
        self.prune.iter().map(|candidate| &candidate.path).collect()
    }
}

#[must_use]
pub fn plan_pruning(
    artifacts: &[ArtifactRecord],
    now: time::OffsetDateTime,
    policy: RetentionPolicy,
) -> RetentionPlan {
    let mut seen_paths = std::collections::BTreeSet::new();
    let mut total_bytes: u128 = 0;
    for record in artifacts {
        assert!(
            seen_paths.insert(&record.path),
            "duplicate artifact path in retention input: {}",
            record.path
        );
        match &record.kind {
            ArtifactKind::Crash { acknowledged_at: Some(acknowledged_at) } => {
                assert!(
                    *acknowledged_at >= record.created_at,
                    "crash acknowledged before creation: {}",
                    record.path
                );
            },
            ArtifactKind::MutationReport { group_key } => {
                assert!(
                    !group_key.is_empty(),
                    "mutation report has empty group_key: {}",
                    record.path
                );
            },
            ArtifactKind::Corpus
            | ArtifactKind::Crash { acknowledged_at: None }
            | ArtifactKind::Log => {},
        }
        total_bytes += u128::from(record.size_bytes);
    }

    let protected_reports = protected_report_indices(artifacts, policy.report_min_keep_per_group);
    let mut decisions: Vec<Option<PruneReason>> = vec![None; artifacts.len()];

    for (index, record) in artifacts.iter().enumerate() {
        let expired = match &record.kind {
            ArtifactKind::Corpus | ArtifactKind::Crash { acknowledged_at: None } => false,
            ArtifactKind::Crash { acknowledged_at: Some(acknowledged_at) } => policy
                .acknowledged_crash_max_age
                .is_some_and(|max_age| age_at_least(now, *acknowledged_at, max_age)),
            ArtifactKind::Log => age_at_least(now, record.created_at, policy.log_max_age),
            ArtifactKind::MutationReport { .. } => {
                !protected_reports.contains(&index)
                    && age_at_least(now, record.created_at, policy.report_max_age)
            },
        };
        if expired {
            decisions[index] = Some(PruneReason::Expired);
        }
    }

    if let Some(max_total_bytes) = policy.max_total_bytes {
        let max_total_bytes_u128 = u128::from(max_total_bytes);
        let mut remaining_bytes: u128 = artifacts
            .iter()
            .enumerate()
            .filter(|(index, _)| decisions[*index].is_none())
            .fold(0_u128, |acc, (_, record)| acc + u128::from(record.size_bytes));

        if remaining_bytes > max_total_bytes_u128 {
            let mut budget_candidates: Vec<(u8, usize)> = artifacts
                .iter()
                .enumerate()
                .filter(|(index, record)| decisions[*index].is_none() && record.size_bytes > 0)
                .filter_map(|(index, record)| match &record.kind {
                    ArtifactKind::Log => Some((0, index)),
                    ArtifactKind::MutationReport { .. } if !protected_reports.contains(&index) => {
                        Some((1, index))
                    },
                    ArtifactKind::Corpus
                    | ArtifactKind::Crash { .. }
                    | ArtifactKind::MutationReport { .. } => None,
                })
                .collect();

            budget_candidates.sort_by(|&(tier_a, idx_a), &(tier_b, idx_b)| {
                (tier_a, artifacts[idx_a].created_at, &artifacts[idx_a].path).cmp(&(
                    tier_b,
                    artifacts[idx_b].created_at,
                    &artifacts[idx_b].path,
                ))
            });

            for (_, index) in budget_candidates {
                decisions[index] = Some(PruneReason::StorageBudgetExceeded);
                remaining_bytes -= u128::from(artifacts[index].size_bytes);
                if remaining_bytes <= max_total_bytes_u128 {
                    break;
                }
            }
        }
    }

    let mut prune = Vec::new();
    let mut reclaimed_total: u128 = 0;
    let mut kept_total: u128 = 0;

    for (index, record) in artifacts.iter().enumerate() {
        match decisions[index] {
            Some(reason) => {
                assert!(
                    !matches!(
                        record.kind,
                        ArtifactKind::Corpus | ArtifactKind::Crash { acknowledged_at: None }
                    ),
                    "unacknowledged crashes and corpora must never be pruned"
                );
                reclaimed_total += u128::from(record.size_bytes);
                prune.push(PruneCandidate {
                    path: record.path.clone(),
                    size_bytes: record.size_bytes,
                    reason,
                });
            },
            None => {
                kept_total += u128::from(record.size_bytes);
            },
        }
    }

    prune.sort_by(|left, right| left.path.cmp(&right.path));

    assert!(prune.len() <= artifacts.len());
    assert_eq!(reclaimed_total + kept_total, total_bytes);
    assert!(prune.windows(2).all(|pair| pair[0].path < pair[1].path));

    let reclaimed_bytes = u64::try_from(reclaimed_total).unwrap_or(u64::MAX);
    let kept_bytes = u64::try_from(kept_total).unwrap_or(u64::MAX);

    RetentionPlan { prune, reclaimed_bytes, kept_bytes }
}

fn age_at_least(
    now: time::OffsetDateTime,
    since: time::OffsetDateTime,
    max_age: std::time::Duration,
) -> bool {
    let elapsed = now - since;
    std::time::Duration::try_from(elapsed).is_ok_and(|age| age >= max_age)
}

fn protected_report_indices(
    artifacts: &[ArtifactRecord],
    min_keep_per_group: u32,
) -> std::collections::BTreeSet<usize> {
    if min_keep_per_group == 0 {
        return std::collections::BTreeSet::new();
    }

    let Ok(keep_count) = usize::try_from(min_keep_per_group) else {
        unreachable!("u32 fits in usize on supported targets");
    };

    let mut by_group: std::collections::BTreeMap<&str, Vec<usize>> =
        std::collections::BTreeMap::new();

    for (index, record) in artifacts.iter().enumerate() {
        if let ArtifactKind::MutationReport { group_key } = &record.kind {
            assert_ne!(group_key, "");
            by_group.entry(group_key.as_str()).or_default().push(index);
        }
    }

    let mut protected = std::collections::BTreeSet::new();
    for indices in by_group.values_mut() {
        indices.sort_by(|&idx_a, &idx_b| {
            (artifacts[idx_b].created_at, &artifacts[idx_b].path)
                .cmp(&(artifacts[idx_a].created_at, &artifacts[idx_a].path))
        });
        for &index in indices.iter().take(keep_count) {
            protected.insert(index);
        }
    }
    assert!(protected.len() <= artifacts.len());
    protected
}
