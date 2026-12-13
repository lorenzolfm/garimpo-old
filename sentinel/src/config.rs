pub const CONFIG_BYTES_MAX: usize = 262_144;
pub const PROBES_MAX: usize = 64;
pub const ROUTES_MAX: usize = 64;
pub const MUTES_MAX: usize = 256;
pub const SUBJECT_PATTERNS_MAX: usize = 64;
pub const LABELS_PER_ROUTE_MAX: usize = 8;
pub const IDENTITY_LABELS_MAX: usize = 16;
pub const MATCHERS_MAX: usize = 16;
pub const LEVELS_MAX: usize = 8;
pub const PROBE_NAME_MAX_LEN: usize = 64;
pub const DATASOURCE_UID_MAX_LEN: usize = 40;
pub const LABEL_NAME_MAX_LEN: usize = 128;
pub const QUERY_MAX_LEN: usize = 4_096;
pub const GITHUB_LABEL_MAX_CHARS: usize = 50;
pub const REPO_OWNER_MAX_LEN: usize = 39;
pub const REPO_NAME_MAX_LEN: usize = 100;
pub const URL_MAX_LEN: usize = 512;
pub const RUNBOOK_MAX_CHARS: usize = 1_024;
pub const REASON_MAX_CHARS: usize = 256;
pub const MATCHER_VALUE_MAX_LEN: usize = 256;
pub const OPENED_PER_SWEEP_MAX: u32 = 50;
pub const OPENED_PER_DAY_MAX: u32 = 200;
pub const COMMENTS_PER_SWEEP_MAX: u32 = 100;
pub const RECURRENCE_HOURS_MIN: u32 = 1;
pub const RECURRENCE_HOURS_MAX: u32 = 24 * 30;
pub const WINDOW_MINUTES_MIN: u32 = 1;
pub const WINDOW_MINUTES_MAX: u32 = 24 * 60;
pub const BASELINE_OFFSET_HOURS_MIN: u32 = 1;
pub const BASELINE_OFFSET_HOURS_MAX: u32 = 24 * 7;
pub const MIN_COUNT_MAX: u32 = 1_000_000_000;
pub const SPIKE_RATIO_MIN: f64 = 1.0;
pub const SPIKE_RATIO_MAX: f64 = 1_000.0;
pub const SAMPLE_LINES_MAX: u32 = 1_000;
pub const ACTIVE_MINUTES_MAX: u32 = 7 * 24 * 60;
pub const LOG_TEMPLATES_MAX: u32 = 20;

const DEFAULT_OPENED_PER_SWEEP: u32 = 3;
const DEFAULT_OPENED_PER_DAY: u32 = 10;
const DEFAULT_COMMENTS_PER_SWEEP: u32 = 5;
const DEFAULT_RECURRENCE_HOURS: u32 = 24;
const DEFAULT_WINDOW_MINUTES: u32 = 60;
const DEFAULT_BASELINE_OFFSET_HOURS: u32 = 24;
const DEFAULT_MIN_COUNT: u32 = 20;
const DEFAULT_SPIKE_RATIO: f64 = 4.0;
const DEFAULT_SAMPLE_LINES: u32 = 200;
const DEFAULT_LOG_TEMPLATES: u32 = 5;
const DEFAULT_SUBJECT_LABEL: &str = "service_name";
const DEFAULT_LEVELS: [&str; 3] = ["error", "critical", "fatal"];
const DEFAULT_ALERT_SUBJECT_LABELS: [&str; 5] =
    ["service_name", "app", "job", "namespace", "alertname"];
const DEFAULT_ALERT_IDENTITY_LABELS: [&str; 1] = ["alertname"];

const _: () = assert!(DEFAULT_OPENED_PER_SWEEP <= OPENED_PER_SWEEP_MAX);
const _: () = assert!(DEFAULT_OPENED_PER_DAY <= OPENED_PER_DAY_MAX);
const _: () = assert!(DEFAULT_COMMENTS_PER_SWEEP <= COMMENTS_PER_SWEEP_MAX);
const _: () = assert!(DEFAULT_SAMPLE_LINES <= SAMPLE_LINES_MAX);
const _: () = assert!(DEFAULT_LOG_TEMPLATES <= LOG_TEMPLATES_MAX);
const _: () = assert!(DEFAULT_LEVELS.len() <= LEVELS_MAX);
const _: () = assert!(DEFAULT_ALERT_SUBJECT_LABELS.len() <= IDENTITY_LABELS_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    errors: Vec<ValidationError>,
}

impl ParseError {
    fn new(errors: Vec<ValidationError>) -> Self {
        assert!(!errors.is_empty(), "a parse error holds at least one validation error");
        Self { errors }
    }

    #[must_use]
    pub fn errors(&self) -> &[ValidationError] {
        &self.errors
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        for (index, error) in self.errors.iter().enumerate() {
            if index > 0 {
                formatter.write_str("; ")?;
            }
            std::fmt::Display::fmt(error, formatter)?;
        }
        Ok(())
    }
}

impl std::error::Error for ParseError {}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    TooLarge { bytes: usize, max: usize },
    Syntax { message: String },
    Invalid { path: String, reason: &'static str },
    OutOfBounds { path: String, value: String, min: String, max: String },
    Duplicate { path: String, value: String },
    TooMany { path: String, count: usize, max: usize },
    NoProbes,
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes, max } => {
                write!(formatter, "sentinel.toml is {bytes} bytes, more than {max}")
            },
            Self::Syntax { message } => write!(formatter, "invalid sentinel.toml: {message}"),
            Self::Invalid { path, reason } => write!(formatter, "{path}: {reason}"),
            Self::OutOfBounds { path, value, min, max } => {
                write!(formatter, "{path}: {value} is outside {min}..={max}")
            },
            Self::Duplicate { path, value } => write!(formatter, "{path}: {value:?} is repeated"),
            Self::TooMany { path, count, max } => {
                write!(formatter, "{path}: {count} entries, more than {max}")
            },
            Self::NoProbes => formatter.write_str("sentinel.toml declares no probe"),
        }
    }
}

impl std::error::Error for ValidationError {}

pub fn parse(input: &str) -> Result<Config, ParseError> {
    if input.len() > CONFIG_BYTES_MAX {
        return Err(ParseError::new(vec![ValidationError::TooLarge {
            bytes: input.len(),
            max: CONFIG_BYTES_MAX,
        }]));
    }
    let raw: RawConfig = toml::from_str(input).map_err(|error| {
        ParseError::new(vec![ValidationError::Syntax { message: error.to_string() }])
    })?;
    let mut errors = Errors::default();
    let config = errors.config(raw);
    match config {
        Some(config) if errors.list.is_empty() => {
            assert!(config.probe_count() > 0);
            Ok(config)
        },
        _ => {
            if errors.list.is_empty() {
                errors.list.push(ValidationError::Syntax {
                    message: "the configuration did not validate".to_owned(),
                });
            }
            Err(ParseError::new(errors.list))
        },
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Config {
    pub(crate) policy: Policy,
    pub(crate) routes: Vec<Route>,
    pub(crate) metric_probes: Vec<MetricProbe>,
    pub(crate) log_probes: Vec<LogProbe>,
    pub(crate) alert_probes: Vec<AlertProbe>,
    pub(crate) mutes: Vec<Mute>,
}

impl Config {
    #[must_use]
    pub const fn policy(&self) -> &Policy {
        &self.policy
    }

    #[must_use]
    pub fn routes(&self) -> &[Route] {
        &self.routes
    }

    #[must_use]
    pub fn metric_probes(&self) -> &[MetricProbe] {
        &self.metric_probes
    }

    #[must_use]
    pub fn log_probes(&self) -> &[LogProbe] {
        &self.log_probes
    }

    #[must_use]
    pub fn alert_probes(&self) -> &[AlertProbe] {
        &self.alert_probes
    }

    #[must_use]
    pub fn mutes(&self) -> &[Mute] {
        &self.mutes
    }

    #[must_use]
    pub fn probe_count(&self) -> usize {
        self.metric_probes.len() + self.log_probes.len() + self.alert_probes.len()
    }

    #[must_use]
    pub fn route_for(&self, subject: &crate::finding::Subject) -> ResolvedRoute<'_> {
        for route in &self.routes {
            if route.subjects.iter().any(|pattern| pattern.matches(subject.as_str())) {
                return ResolvedRoute {
                    repo: &route.repo,
                    labels: &route.labels,
                    evidence: route.evidence,
                };
            }
        }
        ResolvedRoute {
            repo: &self.policy.default_repo,
            labels: &[],
            evidence: self.policy.default_evidence,
        }
    }

    #[must_use]
    pub fn repos(&self) -> Vec<&Repo> {
        let mut repos: Vec<&Repo> = std::iter::once(&self.policy.default_repo)
            .chain(self.routes.iter().map(|route| &route.repo))
            .collect();
        repos.sort();
        repos.dedup();
        repos
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ResolvedRoute<'c> {
    pub repo: &'c Repo,
    pub labels: &'c [GithubLabel],
    pub evidence: EvidencePolicy,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Policy {
    pub(crate) default_repo: Repo,
    pub(crate) default_evidence: EvidencePolicy,
    pub(crate) grafana_url: Option<GrafanaUrl>,
    pub(crate) min_severity: crate::finding::Severity,
    pub(crate) max_opened_per_sweep: u32,
    pub(crate) max_opened_per_day: u32,
    pub(crate) max_comments_per_sweep: u32,
    pub(crate) recurrence_after_hours: u32,
}

impl Policy {
    #[must_use]
    pub const fn default_repo(&self) -> &Repo {
        &self.default_repo
    }

    #[must_use]
    pub const fn default_evidence(&self) -> EvidencePolicy {
        self.default_evidence
    }

    #[must_use]
    pub const fn grafana_url(&self) -> Option<&GrafanaUrl> {
        self.grafana_url.as_ref()
    }

    #[must_use]
    pub const fn min_severity(&self) -> crate::finding::Severity {
        self.min_severity
    }

    #[must_use]
    pub const fn max_opened_per_sweep(&self) -> u32 {
        self.max_opened_per_sweep
    }

    #[must_use]
    pub const fn max_opened_per_day(&self) -> u32 {
        self.max_opened_per_day
    }

    #[must_use]
    pub const fn max_comments_per_sweep(&self) -> u32 {
        self.max_comments_per_sweep
    }

    #[must_use]
    pub fn recurrence_after(&self) -> time::Duration {
        time::Duration::hours(i64::from(self.recurrence_after_hours))
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Route {
    pub(crate) subjects: Vec<SubjectPattern>,
    pub(crate) repo: Repo,
    pub(crate) labels: Vec<GithubLabel>,
    pub(crate) evidence: EvidencePolicy,
}

impl Route {
    #[must_use]
    pub fn subjects(&self) -> &[SubjectPattern] {
        &self.subjects
    }

    #[must_use]
    pub const fn repo(&self) -> &Repo {
        &self.repo
    }

    #[must_use]
    pub fn labels(&self) -> &[GithubLabel] {
        &self.labels
    }

    #[must_use]
    pub const fn evidence(&self) -> EvidencePolicy {
        self.evidence
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum EvidencePolicy {
    Templates,
    Raw,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum Comparison {
    #[serde(rename = ">")]
    Above,
    #[serde(rename = ">=")]
    AtLeast,
    #[serde(rename = "<")]
    Below,
    #[serde(rename = "<=")]
    AtMost,
}

impl Comparison {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Above => ">",
            Self::AtLeast => ">=",
            Self::Below => "<",
            Self::AtMost => "<=",
        }
    }

    #[must_use]
    pub fn breaches(self, value: f64, threshold: f64) -> bool {
        if !value.is_finite() {
            return false;
        }
        match self {
            Self::Above => value > threshold,
            Self::AtLeast => value >= threshold,
            Self::Below => value < threshold,
            Self::AtMost => value <= threshold,
        }
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MetricProbe {
    pub(crate) name: ProbeName,
    pub(crate) datasource_uid: DatasourceUid,
    pub(crate) promql: Query,
    pub(crate) comparison: Comparison,
    pub(crate) threshold: f64,
    pub(crate) identity_labels: Vec<LabelName>,
    pub(crate) subject_label: LabelName,
    pub(crate) severity: crate::finding::Severity,
    pub(crate) title: TitleTemplate,
    pub(crate) runbook: Option<String>,
}

impl MetricProbe {
    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub const fn datasource_uid(&self) -> &DatasourceUid {
        &self.datasource_uid
    }

    #[must_use]
    pub const fn promql(&self) -> &Query {
        &self.promql
    }

    #[must_use]
    pub const fn comparison(&self) -> Comparison {
        self.comparison
    }

    #[must_use]
    pub const fn threshold(&self) -> f64 {
        self.threshold
    }

    #[must_use]
    pub fn identity_labels(&self) -> &[LabelName] {
        &self.identity_labels
    }

    #[must_use]
    pub const fn subject_label(&self) -> &LabelName {
        &self.subject_label
    }

    #[must_use]
    pub const fn severity(&self) -> crate::finding::Severity {
        self.severity
    }

    #[must_use]
    pub const fn title(&self) -> &TitleTemplate {
        &self.title
    }

    #[must_use]
    pub fn runbook(&self) -> Option<&str> {
        self.runbook.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LogProbe {
    pub(crate) name: ProbeName,
    pub(crate) datasource_uid: DatasourceUid,
    pub(crate) selector: StreamSelector,
    pub(crate) levels: Vec<LogLevel>,
    pub(crate) subject_label: LabelName,
    pub(crate) window_minutes: u32,
    pub(crate) baseline_offset_hours: u32,
    pub(crate) min_count: u32,
    pub(crate) spike_ratio: f64,
    pub(crate) sample_lines: u32,
    pub(crate) templates: u32,
    pub(crate) severity: crate::finding::Severity,
    pub(crate) runbook: Option<String>,
}

impl LogProbe {
    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub const fn datasource_uid(&self) -> &DatasourceUid {
        &self.datasource_uid
    }

    #[must_use]
    pub const fn selector(&self) -> &StreamSelector {
        &self.selector
    }

    #[must_use]
    pub fn levels(&self) -> &[LogLevel] {
        &self.levels
    }

    #[must_use]
    pub const fn subject_label(&self) -> &LabelName {
        &self.subject_label
    }

    #[must_use]
    pub const fn window_minutes(&self) -> u32 {
        self.window_minutes
    }

    #[must_use]
    pub const fn baseline_offset_hours(&self) -> u32 {
        self.baseline_offset_hours
    }

    #[must_use]
    pub const fn min_count(&self) -> u32 {
        self.min_count
    }

    #[must_use]
    pub const fn spike_ratio(&self) -> f64 {
        self.spike_ratio
    }

    #[must_use]
    pub const fn sample_lines(&self) -> u32 {
        self.sample_lines
    }

    #[must_use]
    pub const fn templates(&self) -> u32 {
        self.templates
    }

    #[must_use]
    pub const fn severity(&self) -> crate::finding::Severity {
        self.severity
    }

    #[must_use]
    pub fn runbook(&self) -> Option<&str> {
        self.runbook.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct AlertProbe {
    pub(crate) name: ProbeName,
    pub(crate) matchers: Vec<(LabelName, String)>,
    pub(crate) min_active_minutes: u32,
    pub(crate) identity_labels: Vec<LabelName>,
    pub(crate) subject_labels: Vec<LabelName>,
    pub(crate) default_severity: crate::finding::Severity,
}

impl AlertProbe {
    #[must_use]
    pub const fn name(&self) -> &ProbeName {
        &self.name
    }

    #[must_use]
    pub fn matchers(&self) -> &[(LabelName, String)] {
        &self.matchers
    }

    #[must_use]
    pub const fn min_active_minutes(&self) -> u32 {
        self.min_active_minutes
    }

    #[must_use]
    pub fn identity_labels(&self) -> &[LabelName] {
        &self.identity_labels
    }

    #[must_use]
    pub fn subject_labels(&self) -> &[LabelName] {
        &self.subject_labels
    }

    #[must_use]
    pub const fn default_severity(&self) -> crate::finding::Severity {
        self.default_severity
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct Mute {
    pub(crate) fingerprint: Option<crate::fingerprint::Fingerprint>,
    pub(crate) probe: Option<ProbeName>,
    pub(crate) subject: Option<SubjectPattern>,
    pub(crate) reason: String,
}

impl Mute {
    #[must_use]
    pub fn matches(&self, finding: &crate::finding::Finding) -> bool {
        if let Some(fingerprint) = self.fingerprint
            && fingerprint != finding.fingerprint()
        {
            return false;
        }
        if let Some(probe) = &self.probe
            && probe != finding.probe()
        {
            return false;
        }
        if let Some(subject) = &self.subject
            && !subject.matches(finding.subject().as_str())
        {
            return false;
        }
        true
    }

    #[must_use]
    pub fn reason(&self) -> &str {
        &self.reason
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct ProbeName(String);

impl ProbeName {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let bytes = value.as_bytes();
        if bytes.is_empty() || bytes.len() > PROBE_NAME_MAX_LEN {
            return Err("a probe name is 1..=64 characters");
        }
        if !bytes[0].is_ascii_lowercase() {
            return Err("a probe name starts with a lowercase letter");
        }
        if !bytes
            .iter()
            .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || *byte == b'-')
        {
            return Err("a probe name holds only lowercase letters, digits and '-'");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for ProbeName {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct DatasourceUid(String);

impl DatasourceUid {
    fn parse(value: &str) -> Result<Self, &'static str> {
        if value.is_empty() || value.len() > DATASOURCE_UID_MAX_LEN {
            return Err("a datasource UID is 1..=40 characters");
        }
        if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_') {
            return Err("a datasource UID holds only letters, digits, '-' and '_'");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct LabelName(String);

impl LabelName {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let bytes = value.as_bytes();
        if bytes.is_empty() || bytes.len() > LABEL_NAME_MAX_LEN {
            return Err("a label name is 1..=128 characters");
        }
        if !(bytes[0].is_ascii_alphabetic() || bytes[0] == b'_') {
            return Err("a label name starts with a letter or '_'");
        }
        if !bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'_') {
            return Err("a label name holds only letters, digits and '_'");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct Query(String);

impl Query {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let trimmed = value.trim();
        if trimmed.is_empty() || trimmed.len() > QUERY_MAX_LEN {
            return Err("a query is 1..=4096 bytes");
        }
        if trimmed.chars().any(|character| character.is_control() && character != '\n') {
            return Err("a query holds no control characters but newlines");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct StreamSelector(String);

impl StreamSelector {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let trimmed = value.trim();
        if trimmed.len() < 3 || trimmed.len() > QUERY_MAX_LEN {
            return Err("a stream selector is 3..=4096 bytes");
        }
        if !trimmed.starts_with('{') || !trimmed.ends_with('}') {
            return Err("a stream selector is one {label=\"value\", ...} set");
        }
        let inner = &trimmed[1..trimmed.len() - 1];
        if !unquoted_free_of(inner, &['{', '}', '|']) {
            return Err("a stream selector holds no pipeline: the probe adds the level filter");
        }
        if !inner.contains(['=', '~']) {
            return Err("a stream selector holds at least one matcher");
        }
        if trimmed.chars().any(char::is_control) {
            return Err("a stream selector holds no control characters");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn with_label(&self, name: &LabelName, value: &str) -> String {
        let inner = self.0[1..self.0.len() - 1].trim_end().trim_end_matches(',');
        format!("{{{inner}, {}=\"{}\"}}", name.as_str(), escape_logql(value))
    }
}

fn unquoted_free_of(text: &str, forbidden: &[char]) -> bool {
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for character in text.chars() {
        match quote {
            Some(open) => {
                if escaped {
                    escaped = false;
                } else if character == '\\' && open == '"' {
                    escaped = true;
                } else if character == open {
                    quote = None;
                }
            },
            None if character == '"' || character == '`' => quote = Some(character),
            None if forbidden.contains(&character) => return false,
            None => {},
        }
    }
    quote.is_none()
}

#[must_use]
pub fn escape_logql(value: &str) -> String {
    let mut out = String::with_capacity(value.len() + 2);
    for character in value.chars() {
        match character {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            other if other.is_control() => {},
            other => out.push(other),
        }
    }
    out
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct LogLevel(String);

impl LogLevel {
    fn parse(value: &str) -> Result<Self, &'static str> {
        if value.is_empty() || value.len() > 16 {
            return Err("a log level is 1..=16 characters");
        }
        if !value.bytes().all(|byte| byte.is_ascii_lowercase()) {
            return Err("a log level holds only lowercase letters");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
pub struct Repo {
    owner: String,
    name: String,
}

impl Repo {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let Some((owner, name)) = value.split_once('/') else {
            return Err("a repository is owner/name");
        };
        let owner_ok = !owner.is_empty()
            && owner.len() <= REPO_OWNER_MAX_LEN
            && !owner.starts_with('-')
            && owner.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-');
        if !owner_ok {
            return Err("a repository owner is 1..=39 letters, digits or '-', not first");
        }
        let name_ok = !name.is_empty()
            && name.len() <= REPO_NAME_MAX_LEN
            && name != "."
            && name != ".."
            && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte));
        if !name_ok {
            return Err("a repository name is 1..=100 letters, digits, '.', '_' or '-'");
        }
        Ok(Self { owner: owner.to_owned(), name: name.to_owned() })
    }

    #[must_use]
    pub fn owner(&self) -> &str {
        &self.owner
    }

    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }
}

impl std::fmt::Display for Repo {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "{}/{}", self.owner, self.name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct GithubLabel(String);

impl GithubLabel {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let count = value.chars().count();
        if value.trim().is_empty() || count > GITHUB_LABEL_MAX_CHARS {
            return Err("a GitHub label is 1..=50 characters");
        }
        if value.trim() != value {
            return Err("a GitHub label has no leading or trailing space");
        }
        if value.chars().any(|character| {
            character.is_control() || character == ',' || crate::finding::is_invisible(character)
        }) {
            return Err("a GitHub label holds no control characters and no ','");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct SubjectPattern(String);

impl SubjectPattern {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let count = value.chars().count();
        if count == 0 || count > crate::finding::SUBJECT_MAX_CHARS {
            return Err("a subject pattern is 1..=128 characters");
        }
        if value.chars().any(|character| character.is_whitespace() || character.is_control()) {
            return Err("a subject pattern holds no spaces or control characters");
        }
        if value.contains("**") {
            return Err("a subject pattern uses single '*' wildcards");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn matches(&self, subject: &str) -> bool {
        glob_matches(self.0.as_bytes(), subject.as_bytes())
    }
}

fn glob_matches(pattern: &[u8], text: &[u8]) -> bool {
    let (mut p, mut t) = (0_usize, 0_usize);
    let mut star: Option<(usize, usize)> = None;
    while t < text.len() {
        if p < pattern.len() && pattern[p] == b'*' {
            star = Some((p, t));
            p += 1;
        } else if p < pattern.len() && pattern[p] == text[t] {
            p += 1;
            t += 1;
        } else if let Some((star_p, star_t)) = star {
            p = star_p + 1;
            t = star_t + 1;
            star = Some((star_p, star_t + 1));
        } else {
            return false;
        }
    }
    pattern[p..].iter().all(|byte| *byte == b'*')
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct GrafanaUrl(String);

impl GrafanaUrl {
    pub fn parse(value: &str) -> Result<Self, &'static str> {
        let trimmed = value.trim_end_matches('/');
        if trimmed.len() > URL_MAX_LEN {
            return Err("a Grafana URL is at most 512 bytes");
        }
        let rest = trimmed
            .strip_prefix("https://")
            .or_else(|| trimmed.strip_prefix("http://"))
            .ok_or("a Grafana URL starts with https:// or http://")?;
        let host = rest.split('/').next().unwrap_or_default();
        if host.is_empty() {
            return Err("a Grafana URL names a host");
        }
        if trimmed.contains(['?', '#', '@', ' ', '"', '<', '>', '\\', '`'])
            || trimmed.chars().any(char::is_control)
        {
            return Err("a Grafana URL holds no query, fragment, credentials or spaces");
        }
        Ok(Self(trimmed.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(transparent)]
pub struct TitleTemplate(String);

impl TitleTemplate {
    fn parse(value: &str) -> Result<Self, &'static str> {
        let count = value.chars().count();
        if value.trim().is_empty() || count > crate::finding::TITLE_MAX_CHARS {
            return Err("a title is 1..=120 characters");
        }
        if value.chars().any(char::is_control) {
            return Err("a title holds no control characters");
        }
        let mut rest = value;
        while let Some(open) = rest.find('{') {
            let after = &rest[open..];
            let Some(close) = after.find('}') else {
                return Err("a title's '{' is closed by '}'");
            };
            let name = &after[1..close];
            if name != "value" && name != "subject" && LabelName::parse(name).is_err() {
                return Err("a title's placeholders are {value}, {subject} or {<label name>}");
            }
            rest = &after[close + 1..];
        }
        if rest.contains('}') {
            return Err("a title's '}' closes a placeholder");
        }
        Ok(Self(value.to_owned()))
    }

    #[must_use]
    pub fn render(
        &self,
        value: f64,
        subject: &crate::finding::Subject,
        labels: &std::collections::BTreeMap<String, String>,
    ) -> String {
        let mut filled = String::with_capacity(self.0.len() + 32);
        let mut rest = self.0.as_str();
        while let Some(open) = rest.find('{') {
            filled.push_str(&rest[..open]);
            let after = &rest[open..];
            let Some(close) = after.find('}') else {
                break;
            };
            match &after[1..close] {
                "value" => filled.push_str(&format_value(value)),
                "subject" => filled.push_str(subject.as_str()),
                name => filled.push_str(labels.get(name).map_or("", String::as_str)),
            }
            rest = &after[close + 1..];
        }
        filled.push_str(rest);
        crate::finding::one_line(&filled, crate::finding::TITLE_MAX_CHARS)
    }
}

#[must_use]
pub fn format_value(value: f64) -> String {
    if !value.is_finite() {
        return value.to_string();
    }
    if value.fract() == 0.0 && value.abs() < 1e15 {
        return format!("{value:.0}");
    }
    let shown = format!("{value:.3}");
    shown.trim_end_matches('0').trim_end_matches('.').to_owned()
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawConfig {
    sentinel: Option<RawPolicy>,
    #[serde(default)]
    route: Vec<RawRoute>,
    #[serde(default)]
    metric_probe: Vec<RawMetricProbe>,
    #[serde(default)]
    log_probe: Vec<RawLogProbe>,
    #[serde(default)]
    alert_probe: Vec<RawAlertProbe>,
    #[serde(default)]
    mute: Vec<RawMute>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawPolicy {
    default_repo: String,
    default_evidence: Option<EvidencePolicy>,
    grafana_url: Option<String>,
    min_severity: Option<String>,
    max_opened_per_sweep: Option<u32>,
    max_opened_per_day: Option<u32>,
    max_comments_per_sweep: Option<u32>,
    recurrence_after_hours: Option<u32>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawRoute {
    subjects: Vec<String>,
    repo: String,
    #[serde(default)]
    labels: Vec<String>,
    evidence: Option<EvidencePolicy>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMetricProbe {
    name: String,
    datasource_uid: String,
    promql: String,
    op: Comparison,
    threshold: f64,
    #[serde(default)]
    identity_labels: Vec<String>,
    subject_label: String,
    severity: Option<String>,
    title: String,
    runbook: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawLogProbe {
    name: String,
    datasource_uid: String,
    selector: String,
    levels: Option<Vec<String>>,
    subject_label: Option<String>,
    window_minutes: Option<u32>,
    baseline_offset_hours: Option<u32>,
    min_count: Option<u32>,
    spike_ratio: Option<f64>,
    sample_lines: Option<u32>,
    templates: Option<u32>,
    severity: Option<String>,
    runbook: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawAlertProbe {
    name: String,
    #[serde(default)]
    matchers: std::collections::BTreeMap<String, String>,
    min_active_minutes: Option<u32>,
    identity_labels: Option<Vec<String>>,
    subject_labels: Option<Vec<String>>,
    default_severity: Option<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct RawMute {
    fingerprint: Option<String>,
    probe: Option<String>,
    subject: Option<String>,
    reason: String,
}

#[derive(Default)]
struct Errors {
    list: Vec<ValidationError>,
}

impl Errors {
    fn check<T>(
        &mut self,
        path: impl Fn() -> String,
        parsed: Result<T, &'static str>,
    ) -> Option<T> {
        match parsed {
            Ok(value) => Some(value),
            Err(reason) => {
                self.list.push(ValidationError::Invalid { path: path(), reason });
                None
            },
        }
    }

    fn bounded(&mut self, path: &str, value: Option<u32>, default: u32, min: u32, max: u32) -> u32 {
        let chosen = value.unwrap_or(default);
        if chosen < min || chosen > max {
            self.list.push(ValidationError::OutOfBounds {
                path: path.to_owned(),
                value: chosen.to_string(),
                min: min.to_string(),
                max: max.to_string(),
            });
            return default;
        }
        chosen
    }

    fn count(&mut self, path: &str, count: usize, max: usize) {
        if count > max {
            self.list.push(ValidationError::TooMany { path: path.to_owned(), count, max });
        }
    }

    fn severity(&mut self, path: &str, value: Option<&str>) -> crate::finding::Severity {
        let Some(text) = value else {
            return crate::finding::Severity::Warning;
        };
        match text {
            "info" => crate::finding::Severity::Info,
            "warning" => crate::finding::Severity::Warning,
            "critical" => crate::finding::Severity::Critical,
            _ => {
                self.list.push(ValidationError::Invalid {
                    path: path.to_owned(),
                    reason: "a severity is info, warning or critical",
                });
                crate::finding::Severity::Warning
            },
        }
    }

    fn text(&mut self, path: &str, value: Option<String>, max_chars: usize) -> Option<String> {
        let text = value?;
        if text.trim().is_empty() || text.chars().count() > max_chars {
            self.list.push(ValidationError::Invalid {
                path: path.to_owned(),
                reason: "a text is non-blank and within its length",
            });
            return None;
        }
        if text.chars().any(|character| character.is_control() && character != '\n') {
            self.list.push(ValidationError::Invalid {
                path: path.to_owned(),
                reason: "a text holds no control characters but newlines",
            });
            return None;
        }
        Some(text.trim().to_owned())
    }

    fn label_names(&mut self, path: &str, values: &[String], max: usize) -> Vec<LabelName> {
        self.count(path, values.len(), max);
        let mut out: Vec<LabelName> = Vec::with_capacity(values.len().min(max));
        for (index, value) in values.iter().take(max).enumerate() {
            let Some(name) = self.check(|| format!("{path}[{index}]"), LabelName::parse(value))
            else {
                continue;
            };
            if out.contains(&name) {
                self.list.push(ValidationError::Duplicate {
                    path: format!("{path}[{index}]"),
                    value: value.clone(),
                });
                continue;
            }
            out.push(name);
        }
        out
    }

    fn config(&mut self, raw: RawConfig) -> Option<Config> {
        let Some(raw_policy) = raw.sentinel else {
            self.list.push(ValidationError::Invalid {
                path: "sentinel".to_owned(),
                reason: "the [sentinel] table is required",
            });
            return None;
        };
        let policy = self.policy(&raw_policy);
        self.count("route", raw.route.len(), ROUTES_MAX);
        let routes: Vec<Route> = raw
            .route
            .into_iter()
            .take(ROUTES_MAX)
            .enumerate()
            .filter_map(|(index, route)| self.route(index, &route))
            .collect();
        let probes = raw.metric_probe.len() + raw.log_probe.len() + raw.alert_probe.len();
        self.count("probes", probes, PROBES_MAX);
        if probes == 0 {
            self.list.push(ValidationError::NoProbes);
        }
        let metric_probes: Vec<MetricProbe> = raw
            .metric_probe
            .into_iter()
            .take(PROBES_MAX)
            .enumerate()
            .filter_map(|(index, probe)| self.metric_probe(index, probe))
            .collect();
        let log_probes: Vec<LogProbe> = raw
            .log_probe
            .into_iter()
            .take(PROBES_MAX)
            .enumerate()
            .filter_map(|(index, probe)| self.log_probe(index, probe))
            .collect();
        let alert_probes: Vec<AlertProbe> = raw
            .alert_probe
            .into_iter()
            .take(PROBES_MAX)
            .enumerate()
            .filter_map(|(index, probe)| self.alert_probe(index, probe))
            .collect();
        let mut names: Vec<&ProbeName> = Vec::with_capacity(probes);
        let all_names = metric_probes
            .iter()
            .map(|probe| &probe.name)
            .chain(log_probes.iter().map(|probe| &probe.name))
            .chain(alert_probes.iter().map(|probe| &probe.name));
        for name in all_names {
            if names.contains(&name) {
                self.list.push(ValidationError::Duplicate {
                    path: "probes.name".to_owned(),
                    value: name.as_str().to_owned(),
                });
            }
            names.push(name);
        }
        self.count("mute", raw.mute.len(), MUTES_MAX);
        let mutes: Vec<Mute> = raw
            .mute
            .into_iter()
            .take(MUTES_MAX)
            .enumerate()
            .filter_map(|(index, mute)| self.mute(index, mute, &names))
            .collect();
        let policy = policy?;
        Some(Config { policy, routes, metric_probes, log_probes, alert_probes, mutes })
    }

    fn policy(&mut self, raw: &RawPolicy) -> Option<Policy> {
        let default_repo =
            self.check(|| "sentinel.default_repo".to_owned(), Repo::parse(&raw.default_repo));
        let grafana_url = match raw.grafana_url.as_deref() {
            Some(url) => self.check(|| "sentinel.grafana_url".to_owned(), GrafanaUrl::parse(url)),
            None => None,
        };
        let min_severity = self.severity("sentinel.min_severity", raw.min_severity.as_deref());
        let max_opened_per_sweep = self.bounded(
            "sentinel.max_opened_per_sweep",
            raw.max_opened_per_sweep,
            DEFAULT_OPENED_PER_SWEEP,
            0,
            OPENED_PER_SWEEP_MAX,
        );
        let max_opened_per_day = self.bounded(
            "sentinel.max_opened_per_day",
            raw.max_opened_per_day,
            DEFAULT_OPENED_PER_DAY,
            0,
            OPENED_PER_DAY_MAX,
        );
        let max_comments_per_sweep = self.bounded(
            "sentinel.max_comments_per_sweep",
            raw.max_comments_per_sweep,
            DEFAULT_COMMENTS_PER_SWEEP,
            0,
            COMMENTS_PER_SWEEP_MAX,
        );
        let recurrence_after_hours = self.bounded(
            "sentinel.recurrence_after_hours",
            raw.recurrence_after_hours,
            DEFAULT_RECURRENCE_HOURS,
            RECURRENCE_HOURS_MIN,
            RECURRENCE_HOURS_MAX,
        );
        Some(Policy {
            default_repo: default_repo?,
            default_evidence: raw.default_evidence.unwrap_or(EvidencePolicy::Templates),
            grafana_url,
            min_severity,
            max_opened_per_sweep,
            max_opened_per_day,
            max_comments_per_sweep,
            recurrence_after_hours,
        })
    }

    fn route(&mut self, index: usize, raw: &RawRoute) -> Option<Route> {
        let path = format!("route[{index}]");
        if raw.subjects.is_empty() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.subjects"),
                reason: "a route matches at least one subject",
            });
        }
        self.count(&format!("{path}.subjects"), raw.subjects.len(), SUBJECT_PATTERNS_MAX);
        let subjects: Vec<SubjectPattern> = raw
            .subjects
            .iter()
            .take(SUBJECT_PATTERNS_MAX)
            .enumerate()
            .filter_map(|(at, subject)| {
                self.check(|| format!("{path}.subjects[{at}]"), SubjectPattern::parse(subject))
            })
            .collect();
        let repo = self.check(|| format!("{path}.repo"), Repo::parse(&raw.repo));
        self.count(&format!("{path}.labels"), raw.labels.len(), LABELS_PER_ROUTE_MAX);
        let labels: Vec<GithubLabel> = raw
            .labels
            .iter()
            .take(LABELS_PER_ROUTE_MAX)
            .enumerate()
            .filter_map(|(at, label)| {
                self.check(|| format!("{path}.labels[{at}]"), GithubLabel::parse(label))
            })
            .collect();
        Some(Route {
            subjects,
            repo: repo?,
            labels,
            evidence: raw.evidence.unwrap_or(EvidencePolicy::Templates),
        })
    }

    fn metric_probe(&mut self, index: usize, raw: RawMetricProbe) -> Option<MetricProbe> {
        let path = format!("metric_probe[{index}]");
        let name = self.check(|| format!("{path}.name"), ProbeName::parse(&raw.name));
        let datasource_uid = self
            .check(|| format!("{path}.datasource_uid"), DatasourceUid::parse(&raw.datasource_uid));
        let promql = self.check(|| format!("{path}.promql"), Query::parse(&raw.promql));
        if !raw.threshold.is_finite() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.threshold"),
                reason: "a threshold is a finite number",
            });
        }
        let identity_labels = self.label_names(
            &format!("{path}.identity_labels"),
            &raw.identity_labels,
            IDENTITY_LABELS_MAX,
        );
        let subject_label =
            self.check(|| format!("{path}.subject_label"), LabelName::parse(&raw.subject_label));
        let severity = self.severity(&format!("{path}.severity"), raw.severity.as_deref());
        let title = self.check(|| format!("{path}.title"), TitleTemplate::parse(&raw.title));
        let runbook = self.text(&format!("{path}.runbook"), raw.runbook, RUNBOOK_MAX_CHARS);
        Some(MetricProbe {
            name: name?,
            datasource_uid: datasource_uid?,
            promql: promql?,
            comparison: raw.op,
            threshold: if raw.threshold.is_finite() { raw.threshold } else { return None },
            identity_labels,
            subject_label: subject_label?,
            severity,
            title: title?,
            runbook,
        })
    }

    fn log_probe(&mut self, index: usize, raw: RawLogProbe) -> Option<LogProbe> {
        let path = format!("log_probe[{index}]");
        let name = self.check(|| format!("{path}.name"), ProbeName::parse(&raw.name));
        let datasource_uid = self
            .check(|| format!("{path}.datasource_uid"), DatasourceUid::parse(&raw.datasource_uid));
        let selector =
            self.check(|| format!("{path}.selector"), StreamSelector::parse(&raw.selector));
        let raw_levels = raw
            .levels
            .unwrap_or_else(|| DEFAULT_LEVELS.iter().map(|level| (*level).to_owned()).collect());
        if raw_levels.is_empty() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.levels"),
                reason: "a log probe watches at least one level",
            });
        }
        self.count(&format!("{path}.levels"), raw_levels.len(), LEVELS_MAX);
        let levels: Vec<LogLevel> = raw_levels
            .iter()
            .take(LEVELS_MAX)
            .enumerate()
            .filter_map(|(at, level)| {
                self.check(|| format!("{path}.levels[{at}]"), LogLevel::parse(level))
            })
            .collect();
        let subject_label = self.check(
            || format!("{path}.subject_label"),
            LabelName::parse(raw.subject_label.as_deref().unwrap_or(DEFAULT_SUBJECT_LABEL)),
        );
        let window_minutes = self.bounded(
            &format!("{path}.window_minutes"),
            raw.window_minutes,
            DEFAULT_WINDOW_MINUTES,
            WINDOW_MINUTES_MIN,
            WINDOW_MINUTES_MAX,
        );
        let baseline_offset_hours = self.bounded(
            &format!("{path}.baseline_offset_hours"),
            raw.baseline_offset_hours,
            DEFAULT_BASELINE_OFFSET_HOURS,
            BASELINE_OFFSET_HOURS_MIN,
            BASELINE_OFFSET_HOURS_MAX,
        );
        if u64::from(baseline_offset_hours) * 60 < u64::from(window_minutes) {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.baseline_offset_hours"),
                reason: "the baseline window ends before the current window starts",
            });
        }
        let min_count = self.bounded(
            &format!("{path}.min_count"),
            raw.min_count,
            DEFAULT_MIN_COUNT,
            1,
            MIN_COUNT_MAX,
        );
        let spike_ratio = raw.spike_ratio.unwrap_or(DEFAULT_SPIKE_RATIO);
        if !(SPIKE_RATIO_MIN..=SPIKE_RATIO_MAX).contains(&spike_ratio) {
            self.list.push(ValidationError::OutOfBounds {
                path: format!("{path}.spike_ratio"),
                value: spike_ratio.to_string(),
                min: SPIKE_RATIO_MIN.to_string(),
                max: SPIKE_RATIO_MAX.to_string(),
            });
        }
        let sample_lines = self.bounded(
            &format!("{path}.sample_lines"),
            raw.sample_lines,
            DEFAULT_SAMPLE_LINES,
            1,
            SAMPLE_LINES_MAX,
        );
        let templates = self.bounded(
            &format!("{path}.templates"),
            raw.templates,
            DEFAULT_LOG_TEMPLATES,
            1,
            LOG_TEMPLATES_MAX,
        );
        let severity = self.severity(&format!("{path}.severity"), raw.severity.as_deref());
        let runbook = self.text(&format!("{path}.runbook"), raw.runbook, RUNBOOK_MAX_CHARS);
        Some(LogProbe {
            name: name?,
            datasource_uid: datasource_uid?,
            selector: selector?,
            levels,
            subject_label: subject_label?,
            window_minutes,
            baseline_offset_hours,
            min_count,
            spike_ratio: if spike_ratio.is_finite() { spike_ratio } else { DEFAULT_SPIKE_RATIO },
            sample_lines,
            templates,
            severity,
            runbook,
        })
    }

    fn alert_probe(&mut self, index: usize, raw: RawAlertProbe) -> Option<AlertProbe> {
        let path = format!("alert_probe[{index}]");
        let name = self.check(|| format!("{path}.name"), ProbeName::parse(&raw.name));
        self.count(&format!("{path}.matchers"), raw.matchers.len(), MATCHERS_MAX);
        let mut matchers = Vec::with_capacity(raw.matchers.len().min(MATCHERS_MAX));
        for (key, value) in raw.matchers.iter().take(MATCHERS_MAX) {
            let label = self.check(|| format!("{path}.matchers.{key}"), LabelName::parse(key));
            if value.len() > MATCHER_VALUE_MAX_LEN || value.chars().any(char::is_control) {
                self.list.push(ValidationError::Invalid {
                    path: format!("{path}.matchers.{key}"),
                    reason: "a matcher value is at most 256 bytes with no control characters",
                });
                continue;
            }
            if let Some(label) = label {
                matchers.push((label, value.clone()));
            }
        }
        let min_active_minutes = self.bounded(
            &format!("{path}.min_active_minutes"),
            raw.min_active_minutes,
            0,
            0,
            ACTIVE_MINUTES_MAX,
        );
        let identity = raw.identity_labels.unwrap_or_else(|| {
            DEFAULT_ALERT_IDENTITY_LABELS.iter().map(|label| (*label).to_owned()).collect()
        });
        let identity_labels =
            self.label_names(&format!("{path}.identity_labels"), &identity, IDENTITY_LABELS_MAX);
        let subjects = raw.subject_labels.unwrap_or_else(|| {
            DEFAULT_ALERT_SUBJECT_LABELS.iter().map(|label| (*label).to_owned()).collect()
        });
        if subjects.is_empty() {
            self.list.push(ValidationError::Invalid {
                path: format!("{path}.subject_labels"),
                reason: "an alert probe names at least one subject label",
            });
        }
        let subject_labels =
            self.label_names(&format!("{path}.subject_labels"), &subjects, IDENTITY_LABELS_MAX);
        let default_severity =
            self.severity(&format!("{path}.default_severity"), raw.default_severity.as_deref());
        Some(AlertProbe {
            name: name?,
            matchers,
            min_active_minutes,
            identity_labels,
            subject_labels,
            default_severity,
        })
    }

    fn mute(&mut self, index: usize, raw: RawMute, probes: &[&ProbeName]) -> Option<Mute> {
        let path = format!("mute[{index}]");
        if raw.fingerprint.is_none() && raw.probe.is_none() {
            self.list.push(ValidationError::Invalid {
                path,
                reason: "a mute names a fingerprint or a probe",
            });
            return None;
        }
        let fingerprint = match raw.fingerprint.as_deref() {
            Some(hex) => Some(
                self.check(
                    || format!("{path}.fingerprint"),
                    crate::fingerprint::Fingerprint::parse(hex)
                        .map_err(|_| "a fingerprint is 16 lowercase hex characters"),
                )?,
            ),
            None => None,
        };
        let probe = match raw.probe.as_deref() {
            Some(name) => {
                let parsed = self.check(|| format!("{path}.probe"), ProbeName::parse(name))?;
                if !probes.contains(&&parsed) {
                    self.list.push(ValidationError::Invalid {
                        path: format!("{path}.probe"),
                        reason: "a mute names a probe this file declares",
                    });
                    return None;
                }
                Some(parsed)
            },
            None => None,
        };
        let subject = match raw.subject.as_deref() {
            Some(pattern) => {
                Some(self.check(|| format!("{path}.subject"), SubjectPattern::parse(pattern))?)
            },
            None => None,
        };
        let reason = self.text(&format!("{path}.reason"), Some(raw.reason), REASON_MAX_CHARS)?;
        Some(Mute { fingerprint, probe, subject, reason })
    }
}
