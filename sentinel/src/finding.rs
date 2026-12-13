pub const SUBJECT_MAX_CHARS: usize = 128;
pub const TITLE_MAX_CHARS: usize = 120;
pub const EVIDENCE_LABELS_MAX: usize = 32;
pub const EVIDENCE_TEXT_MAX_CHARS: usize = 2_048;
pub const UNKNOWN_SUBJECT: &str = "unknown";

const _: () = assert!(TITLE_MAX_CHARS < 256);
const _: () = assert!(SUBJECT_MAX_CHARS > UNKNOWN_SUBJECT.len());

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Severity {
    Info,
    Warning,
    Critical,
}

impl Severity {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Critical => "critical",
        }
    }

    #[must_use]
    pub fn from_label(value: &str) -> Option<Self> {
        match value.trim().to_ascii_lowercase().as_str() {
            "info" | "informational" | "notice" => Some(Self::Info),
            "warning" | "warn" | "minor" | "major" => Some(Self::Warning),
            "critical" | "crit" | "error" | "page" | "high" => Some(Self::Critical),
            _ => None,
        }
    }
}

impl std::fmt::Display for Severity {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum ProbeKind {
    Metric,
    Logs,
    Alert,
}

impl ProbeKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Metric => "metric",
            Self::Logs => "logs",
            Self::Alert => "alert",
        }
    }
}

impl std::fmt::Display for ProbeKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct Subject(String);

impl Subject {
    #[must_use]
    pub fn from_label(value: Option<&str>) -> Self {
        let cleaned = value.map(|raw| crate::finding::one_line(raw, SUBJECT_MAX_CHARS));
        match cleaned {
            Some(text) if !text.is_empty() => Self(text),
            _ => Self(UNKNOWN_SUBJECT.to_owned()),
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Subject {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct Finding {
    pub(crate) fingerprint: crate::fingerprint::Fingerprint,
    pub(crate) probe: crate::config::ProbeName,
    pub(crate) kind: ProbeKind,
    pub(crate) subject: Subject,
    pub(crate) severity: Severity,
    pub(crate) title: String,
    pub(crate) runbook: Option<String>,
    pub(crate) evidence: Evidence,
}

impl Finding {
    #[must_use]
    pub const fn fingerprint(&self) -> crate::fingerprint::Fingerprint {
        self.fingerprint
    }

    #[must_use]
    pub const fn probe(&self) -> &crate::config::ProbeName {
        &self.probe
    }

    #[must_use]
    pub const fn kind(&self) -> ProbeKind {
        self.kind
    }

    #[must_use]
    pub const fn subject(&self) -> &Subject {
        &self.subject
    }

    #[must_use]
    pub const fn severity(&self) -> Severity {
        self.severity
    }

    #[must_use]
    pub fn title(&self) -> &str {
        &self.title
    }

    #[must_use]
    pub fn runbook(&self) -> Option<&str> {
        self.runbook.as_deref()
    }

    #[must_use]
    pub const fn evidence(&self) -> &Evidence {
        &self.evidence
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum Evidence {
    Metric(MetricEvidence),
    Logs(LogEvidence),
    Alert(AlertEvidence),
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct MetricEvidence {
    pub(crate) datasource_uid: String,
    pub(crate) query: String,
    pub(crate) value: f64,
    pub(crate) comparison: crate::config::Comparison,
    pub(crate) threshold: f64,
    pub(crate) labels: Vec<(String, String)>,
}

impl MetricEvidence {
    #[must_use]
    pub fn datasource_uid(&self) -> &str {
        &self.datasource_uid
    }

    #[must_use]
    pub fn query(&self) -> &str {
        &self.query
    }

    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }

    #[must_use]
    pub const fn comparison(&self) -> crate::config::Comparison {
        self.comparison
    }

    #[must_use]
    pub const fn threshold(&self) -> f64 {
        self.threshold
    }

    #[must_use]
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum LogVerdict {
    New,
    Spike,
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct LogEvidence {
    pub(crate) datasource_uid: String,
    pub(crate) volume_query: String,
    pub(crate) lines_query: String,
    pub(crate) window_minutes: u32,
    pub(crate) baseline_offset_hours: u32,
    pub(crate) current: f64,
    pub(crate) baseline: f64,
    pub(crate) verdict: LogVerdict,
    pub(crate) sampled: usize,
    pub(crate) templates: Vec<crate::template::TemplateCount>,
}

impl LogEvidence {
    #[must_use]
    pub fn datasource_uid(&self) -> &str {
        &self.datasource_uid
    }

    #[must_use]
    pub fn volume_query(&self) -> &str {
        &self.volume_query
    }

    #[must_use]
    pub fn lines_query(&self) -> &str {
        &self.lines_query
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
    pub const fn current(&self) -> f64 {
        self.current
    }

    #[must_use]
    pub const fn baseline(&self) -> f64 {
        self.baseline
    }

    #[must_use]
    pub const fn verdict(&self) -> LogVerdict {
        self.verdict
    }

    #[must_use]
    pub const fn sampled(&self) -> usize {
        self.sampled
    }

    #[must_use]
    pub fn templates(&self) -> &[crate::template::TemplateCount] {
        &self.templates
    }
}

#[derive(Debug, Clone, PartialEq, serde::Serialize)]
pub struct AlertEvidence {
    pub(crate) alertname: String,
    pub(crate) labels: Vec<(String, String)>,
    pub(crate) summary: Option<String>,
    pub(crate) description: Option<String>,
    pub(crate) generator_url: Option<String>,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) starts_at: time::OffsetDateTime,
}

impl AlertEvidence {
    #[must_use]
    pub fn alertname(&self) -> &str {
        &self.alertname
    }

    #[must_use]
    pub fn labels(&self) -> &[(String, String)] {
        &self.labels
    }

    #[must_use]
    pub fn summary(&self) -> Option<&str> {
        self.summary.as_deref()
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }

    #[must_use]
    pub fn generator_url(&self) -> Option<&str> {
        self.generator_url.as_deref()
    }

    #[must_use]
    pub const fn starts_at(&self) -> time::OffsetDateTime {
        self.starts_at
    }
}

#[must_use]
pub fn one_line(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    let mut count = 0_usize;
    let mut pending_space = false;
    for character in text.chars() {
        if character.is_whitespace() || character.is_control() {
            pending_space = !out.is_empty();
            continue;
        }
        if is_invisible(character) {
            continue;
        }
        let needed = if pending_space { 2 } else { 1 };
        if count + needed > max_chars {
            break;
        }
        if pending_space {
            out.push(' ');
            count += 1;
            pending_space = false;
        }
        out.push(character);
        count += 1;
    }
    assert!(out.chars().count() <= max_chars);
    out
}

#[must_use]
pub fn bounded_text(text: &str, max_chars: usize) -> String {
    let mut out = String::with_capacity(text.len().min(max_chars.saturating_mul(4)));
    for (count, character) in text.chars().enumerate() {
        if count >= max_chars {
            break;
        }
        if character == '\n' {
            out.push('\n');
        } else if character.is_control() || is_invisible(character) {
            out.push(' ');
        } else {
            out.push(character);
        }
    }
    out
}

pub(crate) const fn is_invisible(character: char) -> bool {
    matches!(
        character,
        '\u{200B}'..='\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}' | '\u{FEFF}'
    )
}
