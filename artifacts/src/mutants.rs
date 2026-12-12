#[derive(Debug)]
pub enum MutantsParseError {
    InvalidJson(serde_json::Error),
    UnknownOutcomeSummary(String),
    UnexpectedMutantSummary(String),
    EmptyFilePath,
}

impl std::fmt::Display for MutantsParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidJson(error) => write!(formatter, "invalid cargo-mutants JSON: {error}"),
            Self::UnknownOutcomeSummary(summary) => {
                write!(formatter, "unknown cargo-mutants outcome summary '{summary}'")
            },
            Self::UnexpectedMutantSummary(summary) => {
                write!(formatter, "unexpected summary '{summary}' for mutant scenario")
            },
            Self::EmptyFilePath => formatter.write_str("mutant entry has an empty file path"),
        }
    }
}

impl std::error::Error for MutantsParseError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::InvalidJson(error) => Some(error),
            Self::UnknownOutcomeSummary(_)
            | Self::UnexpectedMutantSummary(_)
            | Self::EmptyFilePath => None,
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

#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct Span {
    pub start: Location,
    pub end: Location,
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct MutantKey {
    pub file: String,
    pub span: Span,
    pub function_name: Option<String>,
    pub replacement: String,
}

#[derive(
    Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize, serde::Deserialize,
)]
pub struct SurvivingMutant {
    pub package: Option<String>,
    pub file: String,
    pub span: Span,
    pub function_name: Option<String>,
    pub replacement: String,
    pub genre: Option<String>,
    pub diff_path: Option<String>,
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
            file: self.file.clone(),
            span: self.span,
            function_name: self.function_name.clone(),
            replacement: self.replacement.clone(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MutationReport {
    pub total: u64,
    pub caught: u64,
    pub missed: u64,
    pub unviable: u64,
    pub timeout: u64,
    pub baseline_failed: bool,
    pub missed_mutants: Vec<SurvivingMutant>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct MutationDiff {
    pub newly_missed: Vec<SurvivingMutant>,
    pub newly_caught: Vec<SurvivingMutant>,
    pub still_missed: Vec<SurvivingMutant>,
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
struct RawMutant {
    #[serde(default)]
    package: Option<String>,
    file: String,
    #[serde(default)]
    function: Option<RawFunction>,
    span: Span,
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

    let mut total: u64 = 0;
    let mut caught: u64 = 0;
    let mut missed: u64 = 0;
    let mut unviable: u64 = 0;
    let mut timeout: u64 = 0;
    let mut baseline_failed = false;
    let mut missed_mutants = Vec::new();

    for outcome in raw.outcomes {
        match outcome.scenario {
            RawScenario::Baseline => match outcome.summary.as_str() {
                "Success" => {},
                "Failure" | "Timeout" | "Unviable" => baseline_failed = true,
                other => {
                    return Err(MutantsParseError::UnknownOutcomeSummary(other.to_owned()));
                },
            },
            RawScenario::Mutant(mutant) => {
                if mutant.file.is_empty() {
                    return Err(MutantsParseError::EmptyFilePath);
                }
                match outcome.summary.as_str() {
                    "CaughtMutant" => {
                        total = total.saturating_add(1);
                        caught = caught.saturating_add(1);
                    },
                    "MissedMutant" => {
                        total = total.saturating_add(1);
                        missed = missed.saturating_add(1);
                        missed_mutants.push(SurvivingMutant {
                            package: mutant.package,
                            file: mutant.file,
                            span: mutant.span,
                            function_name: mutant.function.map(RawFunction::into_name),
                            replacement: mutant.replacement,
                            genre: mutant.genre,
                            diff_path: outcome.diff_path,
                            diff: outcome.diff,
                        });
                    },
                    "Unviable" => {
                        total = total.saturating_add(1);
                        unviable = unviable.saturating_add(1);
                    },
                    "Timeout" => {
                        total = total.saturating_add(1);
                        timeout = timeout.saturating_add(1);
                    },
                    "Success" | "Failure" => {
                        return Err(MutantsParseError::UnexpectedMutantSummary(outcome.summary));
                    },
                    other => {
                        return Err(MutantsParseError::UnknownOutcomeSummary(other.to_owned()));
                    },
                }
            },
        }
    }

    missed_mutants.sort_by(|left, right| {
        (
            &left.file,
            left.span.start.line,
            left.span.start.column,
            left.span.end.line,
            left.span.end.column,
            &left.function_name,
            &left.replacement,
        )
            .cmp(&(
                &right.file,
                right.span.start.line,
                right.span.start.column,
                right.span.end.line,
                right.span.end.column,
                &right.function_name,
                &right.replacement,
            ))
    });

    Ok(MutationReport { total, caught, missed, unviable, timeout, baseline_failed, missed_mutants })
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

    MutationDiff { newly_missed, newly_caught, still_missed }
}
