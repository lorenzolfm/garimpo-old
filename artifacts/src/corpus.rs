pub const DEFAULT_MAX_RUNS_SINCE_MERGE: u32 = 10;
pub const DEFAULT_MAX_ENTRIES: u64 = 10_000;
pub const DEFAULT_MAX_TOTAL_BYTES: u64 = 64 * 1024 * 1024;
pub const DEFAULT_MIN_INTERVAL_SECONDS: u64 = 86_400;

pub const MAX_RUNS_SINCE_MERGE_LIMIT: u32 = 100_000;
pub const MAX_ENTRIES_LIMIT: u64 = 100_000_000;
pub const MAX_TOTAL_BYTES_LIMIT: u64 = 1024 * 1024 * 1024 * 1024;
pub const MIN_INTERVAL_SECONDS_LIMIT: u64 = 365 * 86_400;

pub const STAGING_DIR_PREFIX: &str = ".merge-";
pub const MERGE_CONTROL_SUFFIX: &str = ".control";

const _: () = assert!(DEFAULT_MAX_RUNS_SINCE_MERGE > 0);
const _: () = assert!(DEFAULT_MAX_RUNS_SINCE_MERGE <= MAX_RUNS_SINCE_MERGE_LIMIT);
const _: () = assert!(DEFAULT_MAX_ENTRIES > 0);
const _: () = assert!(DEFAULT_MAX_ENTRIES <= MAX_ENTRIES_LIMIT);
const _: () = assert!(DEFAULT_MAX_TOTAL_BYTES > 0);
const _: () = assert!(DEFAULT_MAX_TOTAL_BYTES <= MAX_TOTAL_BYTES_LIMIT);
const _: () = assert!(DEFAULT_MIN_INTERVAL_SECONDS <= MIN_INTERVAL_SECONDS_LIMIT);
const _: () = assert!(MIN_INTERVAL_SECONDS_LIMIT <= i64::MAX.cast_unsigned());
const _: () = assert!(
    STAGING_DIR_PREFIX.len() + MERGE_CONTROL_SUFFIX.len() < crate::layout::SEGMENT_BYTES_MAX
);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MinimizationPolicyError {
    ZeroRunsThreshold,
    RunsThresholdTooHigh { value: u32, max: u32 },
    ZeroEntriesThreshold,
    EntriesThresholdTooHigh { value: u64, max: u64 },
    ZeroBytesThreshold,
    BytesThresholdTooHigh { value: u64, max: u64 },
    IntervalTooLong { value: u64, max: u64 },
}

impl std::fmt::Display for MinimizationPolicyError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ZeroRunsThreshold => {
                formatter.write_str("max_runs_since_merge must be greater than zero")
            },
            Self::RunsThresholdTooHigh { value, max } => {
                write!(formatter, "max_runs_since_merge {value} exceeds maximum of {max}")
            },
            Self::ZeroEntriesThreshold => {
                formatter.write_str("max_entries must be greater than zero")
            },
            Self::EntriesThresholdTooHigh { value, max } => {
                write!(formatter, "max_entries {value} exceeds maximum of {max}")
            },
            Self::ZeroBytesThreshold => {
                formatter.write_str("max_total_bytes must be greater than zero")
            },
            Self::BytesThresholdTooHigh { value, max } => {
                write!(formatter, "max_total_bytes {value} exceeds maximum of {max}")
            },
            Self::IntervalTooLong { value, max } => {
                write!(formatter, "min_interval_seconds {value} exceeds maximum of {max}")
            },
        }
    }
}

impl std::error::Error for MinimizationPolicyError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
pub struct MinimizationPolicy {
    max_runs_since_merge: u32,
    max_entries: u64,
    max_total_bytes: u64,
    min_interval_seconds: u64,
}

impl MinimizationPolicy {
    pub fn new(
        max_runs_since_merge: u32,
        max_entries: u64,
        max_total_bytes: u64,
        min_interval_seconds: u64,
    ) -> Result<Self, MinimizationPolicyError> {
        if max_runs_since_merge == 0 {
            return Err(MinimizationPolicyError::ZeroRunsThreshold);
        }
        if max_runs_since_merge > MAX_RUNS_SINCE_MERGE_LIMIT {
            return Err(MinimizationPolicyError::RunsThresholdTooHigh {
                value: max_runs_since_merge,
                max: MAX_RUNS_SINCE_MERGE_LIMIT,
            });
        }
        if max_entries == 0 {
            return Err(MinimizationPolicyError::ZeroEntriesThreshold);
        }
        if max_entries > MAX_ENTRIES_LIMIT {
            return Err(MinimizationPolicyError::EntriesThresholdTooHigh {
                value: max_entries,
                max: MAX_ENTRIES_LIMIT,
            });
        }
        if max_total_bytes == 0 {
            return Err(MinimizationPolicyError::ZeroBytesThreshold);
        }
        if max_total_bytes > MAX_TOTAL_BYTES_LIMIT {
            return Err(MinimizationPolicyError::BytesThresholdTooHigh {
                value: max_total_bytes,
                max: MAX_TOTAL_BYTES_LIMIT,
            });
        }
        if min_interval_seconds > MIN_INTERVAL_SECONDS_LIMIT {
            return Err(MinimizationPolicyError::IntervalTooLong {
                value: min_interval_seconds,
                max: MIN_INTERVAL_SECONDS_LIMIT,
            });
        }
        assert!(max_runs_since_merge > 0);
        assert!(max_runs_since_merge <= MAX_RUNS_SINCE_MERGE_LIMIT);
        assert!(max_entries > 0);
        assert!(max_entries <= MAX_ENTRIES_LIMIT);
        assert!(max_total_bytes > 0);
        assert!(max_total_bytes <= MAX_TOTAL_BYTES_LIMIT);
        assert!(min_interval_seconds <= MIN_INTERVAL_SECONDS_LIMIT);
        Ok(Self { max_runs_since_merge, max_entries, max_total_bytes, min_interval_seconds })
    }

    #[must_use]
    pub const fn max_runs_since_merge(self) -> u32 {
        self.max_runs_since_merge
    }

    #[must_use]
    pub const fn max_entries(self) -> u64 {
        self.max_entries
    }

    #[must_use]
    pub const fn max_total_bytes(self) -> u64 {
        self.max_total_bytes
    }

    #[must_use]
    pub const fn min_interval_seconds(self) -> u64 {
        self.min_interval_seconds
    }
}

impl Default for MinimizationPolicy {
    fn default() -> Self {
        Self {
            max_runs_since_merge: DEFAULT_MAX_RUNS_SINCE_MERGE,
            max_entries: DEFAULT_MAX_ENTRIES,
            max_total_bytes: DEFAULT_MAX_TOTAL_BYTES,
            min_interval_seconds: DEFAULT_MIN_INTERVAL_SECONDS,
        }
    }
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMinimizationPolicy {
    max_runs_since_merge: u32,
    max_entries: u64,
    max_total_bytes: u64,
    min_interval_seconds: u64,
}

impl<'de> serde::Deserialize<'de> for MinimizationPolicy {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <RawMinimizationPolicy as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(
            raw.max_runs_since_merge,
            raw.max_entries,
            raw.max_total_bytes,
            raw.min_interval_seconds,
        )
        .map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CorpusStats {
    pub project: String,
    pub target: String,
    pub entry_count: u64,
    pub total_bytes: u64,
    pub runs_since_last_merge: u32,
    pub last_minimized_at: Option<time::OffsetDateTime>,
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
#[serde(rename_all = "snake_case")]
pub enum MinimizationTrigger {
    RunsThreshold,
    EntryCountThreshold,
    ByteSizeThreshold,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SkipReason {
    EmptyCorpus,
    BelowThresholds,
    CooldownActive { remaining_seconds: std::num::NonZeroU64 },
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MinimizationPlan {
    source_corpus_dir: crate::layout::RelativePath,
    staging_corpus_dir: crate::layout::RelativePath,
    merge_control_file: crate::layout::RelativePath,
    reasons: Vec<MinimizationTrigger>,
}

impl MinimizationPlan {
    #[must_use]
    pub fn source_corpus_dir(&self) -> &crate::layout::RelativePath {
        &self.source_corpus_dir
    }

    #[must_use]
    pub fn staging_corpus_dir(&self) -> &crate::layout::RelativePath {
        &self.staging_corpus_dir
    }

    #[must_use]
    pub fn merge_control_file(&self) -> &crate::layout::RelativePath {
        &self.merge_control_file
    }

    #[must_use]
    pub fn reasons(&self) -> &[MinimizationTrigger] {
        &self.reasons
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinimizationDecision {
    Skip(SkipReason),
    Minimize(MinimizationPlan),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum MinimizationPlanError {
    InvalidPath(crate::layout::PathError),
    InconsistentStats { entry_count: u64, total_bytes: u64 },
}

impl From<crate::layout::PathError> for MinimizationPlanError {
    fn from(error: crate::layout::PathError) -> Self {
        Self::InvalidPath(error)
    }
}

impl std::fmt::Display for MinimizationPlanError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidPath(error) => write!(formatter, "invalid corpus path: {error}"),
            Self::InconsistentStats { entry_count, total_bytes } => write!(
                formatter,
                "inconsistent corpus stats: entry_count is {entry_count} but total_bytes is \
                 {total_bytes}",
            ),
        }
    }
}

impl std::error::Error for MinimizationPlanError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidPath(error) => Some(error),
            Self::InconsistentStats { .. } => None,
        }
    }
}

pub fn plan_minimization(
    policy: MinimizationPolicy,
    stats: &CorpusStats,
    now: time::OffsetDateTime,
    merge_run_id: &str,
) -> Result<MinimizationDecision, MinimizationPlanError> {
    let layout = crate::layout::Layout::for_project(&stats.project)?;
    let source_corpus_dir = layout.corpus_dir(&stats.target)?;
    crate::layout::validate_component(merge_run_id, "merge_run_id")?;

    let corpus_root = layout.project_dir().join_segment("corpus")?;
    let staging_segment = format!("{STAGING_DIR_PREFIX}{merge_run_id}-{}", stats.target);
    let control_segment = format!("{staging_segment}{MERGE_CONTROL_SUFFIX}");
    let staging_corpus_dir = corpus_root.join_segment(&staging_segment)?;
    let merge_control_file = corpus_root.join_segment(&control_segment)?;

    assert_ne!(source_corpus_dir, staging_corpus_dir);
    assert_ne!(source_corpus_dir, merge_control_file);
    assert_ne!(staging_corpus_dir, merge_control_file);
    assert!(source_corpus_dir.starts_with_dir(&corpus_root));
    assert!(staging_corpus_dir.starts_with_dir(&corpus_root));
    assert!(merge_control_file.starts_with_dir(&corpus_root));
    assert!(!staging_corpus_dir.starts_with_dir(&source_corpus_dir));
    assert!(!source_corpus_dir.starts_with_dir(&staging_corpus_dir));
    assert!(!merge_control_file.starts_with_dir(&source_corpus_dir));
    assert!(!merge_control_file.starts_with_dir(&staging_corpus_dir));

    if stats.entry_count == 0 {
        if stats.total_bytes > 0 {
            return Err(MinimizationPlanError::InconsistentStats {
                entry_count: stats.entry_count,
                total_bytes: stats.total_bytes,
            });
        }
        return Ok(MinimizationDecision::Skip(SkipReason::EmptyCorpus));
    }

    let mut reasons = Vec::with_capacity(3);
    if stats.runs_since_last_merge >= policy.max_runs_since_merge {
        reasons.push(MinimizationTrigger::RunsThreshold);
    }
    if stats.entry_count >= policy.max_entries {
        reasons.push(MinimizationTrigger::EntryCountThreshold);
    }
    if stats.total_bytes >= policy.max_total_bytes {
        reasons.push(MinimizationTrigger::ByteSizeThreshold);
    }

    if reasons.is_empty() {
        return Ok(MinimizationDecision::Skip(SkipReason::BelowThresholds));
    }

    if let Some(last_minimized_at) = stats.last_minimized_at {
        let Ok(interval_i64) = i64::try_from(policy.min_interval_seconds) else {
            unreachable!("validated min_interval_seconds fits in i64");
        };
        let min_interval = time::Duration::seconds(interval_i64);
        let elapsed = now - last_minimized_at;
        if elapsed < min_interval {
            let remaining = min_interval.checked_sub(elapsed).unwrap_or(time::Duration::MAX);
            assert!(remaining.is_positive());
            let whole = remaining.whole_seconds();
            let subsec_nanos = remaining.subsec_nanoseconds();
            assert!(whole >= 0);
            assert!(subsec_nanos >= 0);
            let extra = i64::from(subsec_nanos > 0);
            let ceil_secs = whole.saturating_add(extra);
            let Ok(remaining_u64) = u64::try_from(ceil_secs) else {
                unreachable!("positive remaining duration fits in u64");
            };
            let Some(remaining_seconds) = std::num::NonZeroU64::new(remaining_u64) else {
                unreachable!("positive remaining duration rounds up to at least 1 second");
            };
            return Ok(MinimizationDecision::Skip(SkipReason::CooldownActive {
                remaining_seconds,
            }));
        }
    }

    assert!((1..=3).contains(&reasons.len()));
    assert!(reasons.windows(2).all(|pair| pair[0] < pair[1]));
    Ok(MinimizationDecision::Minimize(MinimizationPlan {
        source_corpus_dir,
        staging_corpus_dir,
        merge_control_file,
        reasons,
    }))
}
