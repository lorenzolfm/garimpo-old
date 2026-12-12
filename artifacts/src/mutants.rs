pub const OUTCOMES_MAX: usize = 100_000;

const _: () = assert!(OUTCOMES_MAX > 0);
const _: () = assert!(usize::BITS <= u64::BITS);

#[derive(Debug)]
pub enum MutantsParseError {
    InvalidJson(serde_json::Error),
    TooManyOutcomes { count: usize, max: usize },
    UnknownOutcomeSummary(String),
    UnexpectedBaselineSummary(String),
    UnexpectedMutantSummary(String),
    InvalidFilePath(crate::layout::PathError),
    InvalidDiffPath(crate::layout::PathError),
    InvalidSpan { start: Location, end: Location },
}

impl std::fmt::Display for MutantsParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson(error) => write!(formatter, "invalid cargo-mutants JSON: {error}"),
            Self::TooManyOutcomes { count, max } => {
                write!(formatter, "cargo-mutants outcomes count {count} exceeds maximum of {max}")
            },
            Self::UnknownOutcomeSummary(summary) => {
                write!(formatter, "unknown cargo-mutants outcome summary '{summary}'")
            },
            Self::UnexpectedBaselineSummary(summary) => {
                write!(formatter, "unexpected summary '{summary}' for baseline scenario")
            },
            Self::UnexpectedMutantSummary(summary) => {
                write!(formatter, "unexpected summary '{summary}' for mutant scenario")
            },
            Self::InvalidFilePath(error) => {
                write!(formatter, "invalid mutant file path: {error}")
            },
            Self::InvalidDiffPath(error) => {
                write!(formatter, "invalid mutant diff path: {error}")
            },
            Self::InvalidSpan { start, end } => write!(
                formatter,
                "invalid mutant span: end {}:{} precedes start {}:{}",
                end.line, end.column, start.line, start.column
            ),
        }
    }
}

impl std::error::Error for MutantsParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidJson(error) => Some(error),
            Self::InvalidFilePath(error) | Self::InvalidDiffPath(error) => Some(error),
            Self::TooManyOutcomes { .. }
            | Self::UnknownOutcomeSummary(_)
            | Self::UnexpectedBaselineSummary(_)
            | Self::UnexpectedMutantSummary(_)
            | Self::InvalidSpan { .. } => None,
        }
    }
}

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Location {
    pub line: u32,
    pub column: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct Span {
    start: Location,
    end: Location,
}

impl Span {
    pub fn new(start: Location, end: Location) -> Result<Self, MutantsParseError> {
        if end < start {
            return Err(MutantsParseError::InvalidSpan { start, end });
        }
        Ok(Self { start, end })
    }

    #[must_use]
    pub const fn start(self) -> Location {
        self.start
    }

    #[must_use]
    pub const fn end(self) -> Location {
        self.end
    }
}

impl<'de> serde::Deserialize<'de> for Span {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <RawSpan as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(raw.start, raw.end).map_err(serde::de::Error::custom)
    }
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct MutantKey {
    pub package: Option<String>,
    pub file: crate::layout::RelativePath,
    pub span: Span,
    pub function_name: Option<String>,
    pub replacement: String,
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct SurvivingMutant {
    pub package: Option<String>,
    pub file: crate::layout::RelativePath,
    pub span: Span,
    pub function_name: Option<String>,
    pub replacement: String,
    pub genre: Option<String>,
    pub diff_path: Option<crate::layout::RelativePath>,
    pub diff: Option<String>,
}

impl SurvivingMutant {
    #[must_use]
    pub const fn line(&self) -> u32 {
        self.span.start.line
    }

    #[must_use]
    pub const fn column(&self) -> u32 {
        self.span.start.column
    }

    #[must_use]
    pub fn key(&self) -> MutantKey {
        MutantKey {
            package: self.package.clone(),
            file: self.file.clone(),
            span: self.span,
            function_name: self.function_name.clone(),
            replacement: self.replacement.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MutationReport {
    pub caught: u64,
    pub unviable: u64,
    pub timeout: u64,
    pub baseline_failed: bool,
    pub missed_mutants: Vec<SurvivingMutant>,
}

impl MutationReport {
    #[must_use]
    pub fn missed(&self) -> u64 {
        usize_to_u64(self.missed_mutants.len())
    }

    #[must_use]
    pub fn total(&self) -> u64 {
        self.caught
            .saturating_add(self.missed())
            .saturating_add(self.unviable)
            .saturating_add(self.timeout)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MutationDiff {
    pub newly_missed: Vec<SurvivingMutant>,
    pub newly_caught: Vec<SurvivingMutant>,
    pub still_missed: Vec<SurvivingMutant>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum OutcomeSummary {
    Success,
    Failure,
    CaughtMutant,
    MissedMutant,
    Unviable,
    Timeout,
}

impl OutcomeSummary {
    fn parse(raw: &str) -> Result<Self, MutantsParseError> {
        match raw {
            "Success" => Ok(Self::Success),
            "Failure" => Ok(Self::Failure),
            "CaughtMutant" => Ok(Self::CaughtMutant),
            "MissedMutant" => Ok(Self::MissedMutant),
            "Unviable" => Ok(Self::Unviable),
            "Timeout" => Ok(Self::Timeout),
            other => Err(MutantsParseError::UnknownOutcomeSummary(other.to_owned())),
        }
    }
}

#[derive(serde::Deserialize)]
struct RawOutcomesFile {
    outcomes: Vec<RawOutcome>,
}

#[derive(serde::Deserialize)]
struct RawOutcome {
    scenario: RawScenario,
    summary: String,
    #[serde(default)]
    diff_path: Option<String>,
    #[serde(default)]
    diff: Option<String>,
}

#[derive(serde::Deserialize)]
enum RawScenario {
    Baseline,
    Mutant(RawMutant),
}

#[derive(serde::Deserialize)]
struct RawSpan {
    start: Location,
    end: Location,
}

#[derive(serde::Deserialize)]
struct RawMutant {
    #[serde(default)]
    package: Option<String>,
    file: String,
    #[serde(default)]
    function: Option<RawFunction>,
    span: RawSpan,
    replacement: String,
    #[serde(default)]
    genre: Option<String>,
}

#[derive(serde::Deserialize)]
#[serde(untagged)]
enum RawFunction {
    Detailed { function_name: String },
    Name(String),
}

impl RawFunction {
    fn into_name(self) -> String {
        match self {
            Self::Detailed { function_name } | Self::Name(function_name) => function_name,
        }
    }
}

pub fn parse_outcomes_json(json: &str) -> Result<MutationReport, MutantsParseError> {
    let raw: RawOutcomesFile =
        serde_json::from_str(json).map_err(MutantsParseError::InvalidJson)?;

    if raw.outcomes.len() > OUTCOMES_MAX {
        return Err(MutantsParseError::TooManyOutcomes {
            count: raw.outcomes.len(),
            max: OUTCOMES_MAX,
        });
    }

    let mut caught: u64 = 0;
    let mut unviable: u64 = 0;
    let mut timeout: u64 = 0;
    let mut baseline_failed = false;
    let mut missed_mutants = Vec::new();

    for outcome in raw.outcomes {
        let summary = OutcomeSummary::parse(&outcome.summary)?;
        match outcome.scenario {
            RawScenario::Baseline => match summary {
                OutcomeSummary::Success => {},
                OutcomeSummary::Failure | OutcomeSummary::Timeout | OutcomeSummary::Unviable => {
                    baseline_failed = true;
                },
                OutcomeSummary::CaughtMutant | OutcomeSummary::MissedMutant => {
                    return Err(MutantsParseError::UnexpectedBaselineSummary(outcome.summary));
                },
            },
            RawScenario::Mutant(mutant) => {
                let file = crate::layout::RelativePath::parse(&mutant.file)
                    .map_err(MutantsParseError::InvalidFilePath)?;
                let span = Span::new(mutant.span.start, mutant.span.end)?;
                let diff_path = outcome
                    .diff_path
                    .as_deref()
                    .map(crate::layout::RelativePath::parse)
                    .transpose()
                    .map_err(MutantsParseError::InvalidDiffPath)?;

                match summary {
                    OutcomeSummary::CaughtMutant => {
                        caught = caught.saturating_add(1);
                    },
                    OutcomeSummary::MissedMutant => {
                        missed_mutants.push(SurvivingMutant {
                            package: mutant.package,
                            file,
                            span,
                            function_name: mutant.function.map(RawFunction::into_name),
                            replacement: mutant.replacement,
                            genre: mutant.genre,
                            diff_path,
                            diff: outcome.diff,
                        });
                    },
                    OutcomeSummary::Unviable => {
                        unviable = unviable.saturating_add(1);
                    },
                    OutcomeSummary::Timeout => {
                        timeout = timeout.saturating_add(1);
                    },
                    OutcomeSummary::Success | OutcomeSummary::Failure => {
                        return Err(MutantsParseError::UnexpectedMutantSummary(outcome.summary));
                    },
                }
            },
        }
    }

    missed_mutants.sort_by(|left, right| {
        (
            &left.file,
            left.span.start,
            left.span.end,
            &left.package,
            &left.function_name,
            &left.replacement,
            &left.genre,
        )
            .cmp(&(
                &right.file,
                right.span.start,
                right.span.end,
                &right.package,
                &right.function_name,
                &right.replacement,
                &right.genre,
            ))
    });

    assert!(missed_mutants.len() <= OUTCOMES_MAX);
    let report = MutationReport { caught, unviable, timeout, baseline_failed, missed_mutants };
    assert_eq!(report.total(), report.caught + report.missed() + report.unviable + report.timeout);
    Ok(report)
}

#[must_use]
pub fn diff_reports(previous: &MutationReport, current: &MutationReport) -> MutationDiff {
    let previous_by_key: std::collections::BTreeMap<MutantKey, &SurvivingMutant> =
        previous.missed_mutants.iter().map(|mutant| (mutant.key(), mutant)).collect();
    let current_by_key: std::collections::BTreeMap<MutantKey, &SurvivingMutant> =
        current.missed_mutants.iter().map(|mutant| (mutant.key(), mutant)).collect();

    let mut newly_missed = Vec::new();
    let mut still_missed = Vec::new();
    for (key, mutant) in &current_by_key {
        if previous_by_key.contains_key(key) {
            still_missed.push((*mutant).clone());
        } else {
            newly_missed.push((*mutant).clone());
        }
    }

    let mut newly_caught = Vec::new();
    for (key, mutant) in &previous_by_key {
        if !current_by_key.contains_key(key) {
            newly_caught.push((*mutant).clone());
        }
    }

    assert_eq!(newly_missed.len() + still_missed.len(), current_by_key.len());
    assert_eq!(newly_caught.len() + still_missed.len(), previous_by_key.len());

    MutationDiff { newly_missed, newly_caught, still_missed }
}

fn usize_to_u64(value: usize) -> u64 {
    let Ok(converted) = u64::try_from(value) else {
        unreachable!("usize fits in u64 on supported targets");
    };
    converted
}
