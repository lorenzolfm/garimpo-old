pub const DEFAULT_LOG_RETENTION_DAYS: i64 = 30;
pub const DEFAULT_REPORT_RETENTION_DAYS: i64 = 90;
pub const DEFAULT_REPORT_MIN_KEEP_PER_GROUP: usize = 20;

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
    pub log_max_age: time::Duration,
    pub report_max_age: time::Duration,
    pub report_min_keep_per_group: usize,
    pub acknowledged_crash_max_age: Option<time::Duration>,
    pub max_total_bytes: Option<u64>,
}

impl Default for RetentionPolicy {
    fn default() -> Self {
        Self {
            log_max_age: time::Duration::days(DEFAULT_LOG_RETENTION_DAYS),
            report_max_age: time::Duration::days(DEFAULT_REPORT_RETENTION_DAYS),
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
    let protected_reports = protected_report_indices(artifacts, policy.report_min_keep_per_group);
    let mut decisions: Vec<Option<PruneReason>> = vec![None; artifacts.len()];

    for (index, record) in artifacts.iter().enumerate() {
        let expired = match &record.kind {
            ArtifactKind::Corpus | ArtifactKind::Crash { acknowledged_at: None } => false,
            ArtifactKind::Crash { acknowledged_at: Some(acknowledged_at) } => policy
                .acknowledged_crash_max_age
                .is_some_and(|max_age| now - *acknowledged_at >= max_age),
            ArtifactKind::Log => now - record.created_at >= policy.log_max_age,
            ArtifactKind::MutationReport { .. } => {
                !protected_reports.contains(&index)
                    && now - record.created_at >= policy.report_max_age
            },
        };
        if expired {
            decisions[index] = Some(PruneReason::Expired);
        }
    }

    if let Some(max_total_bytes) = policy.max_total_bytes {
        let mut remaining_bytes: u64 = artifacts
            .iter()
            .enumerate()
            .filter(|(index, _)| decisions[*index].is_none())
            .fold(0_u64, |acc, (_, record)| acc.saturating_add(record.size_bytes));

        if remaining_bytes > max_total_bytes {
            let mut budget_candidates: Vec<(u8, usize)> = artifacts
                .iter()
                .enumerate()
                .filter(|(index, _)| decisions[*index].is_none())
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
                if remaining_bytes <= max_total_bytes {
                    break;
                }
                decisions[index] = Some(PruneReason::StorageBudgetExceeded);
                remaining_bytes = remaining_bytes.saturating_sub(artifacts[index].size_bytes);
            }
        }
    }

    let mut prune = Vec::new();
    let mut reclaimed_bytes: u64 = 0;
    let mut kept_bytes: u64 = 0;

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
                reclaimed_bytes = reclaimed_bytes.saturating_add(record.size_bytes);
                prune.push(PruneCandidate {
                    path: record.path.clone(),
                    size_bytes: record.size_bytes,
                    reason,
                });
            },
            None => {
                kept_bytes = kept_bytes.saturating_add(record.size_bytes);
            },
        }
    }

    prune.sort_by(|left, right| left.path.cmp(&right.path));

    RetentionPlan { prune, reclaimed_bytes, kept_bytes }
}

fn protected_report_indices(
    artifacts: &[ArtifactRecord],
    min_keep_per_group: usize,
) -> std::collections::BTreeSet<usize> {
    let mut by_group: std::collections::BTreeMap<&str, Vec<usize>> =
        std::collections::BTreeMap::new();

    for (index, record) in artifacts.iter().enumerate() {
        if let ArtifactKind::MutationReport { group_key } = &record.kind {
            by_group.entry(group_key.as_str()).or_default().push(index);
        }
    }

    let mut protected = std::collections::BTreeSet::new();
    for indices in by_group.values_mut() {
        indices.sort_by(|&idx_a, &idx_b| {
            (artifacts[idx_b].created_at, &artifacts[idx_b].path)
                .cmp(&(artifacts[idx_a].created_at, &artifacts[idx_a].path))
        });
        for &index in indices.iter().take(min_keep_per_group) {
            protected.insert(index);
        }
    }
    protected
}
