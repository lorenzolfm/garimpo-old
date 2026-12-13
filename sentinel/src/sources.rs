pub const BODY_BYTES_MAX: usize = 16 * 1024 * 1024;
pub const SERIES_MAX: usize = 10_000;
pub const LABELS_PER_SERIES_MAX: usize = 128;
pub const LABEL_VALUE_MAX_BYTES: usize = 4_096;
pub const LINES_MAX: usize = 5_000;
pub const LINE_MAX_BYTES: usize = 64 * 1024;
pub const ALERTS_MAX: usize = 5_000;
pub const ANNOTATION_MAX_CHARS: usize = 4_096;

const _: () = assert!(SERIES_MAX > 0);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SourceError {
    TooLarge { bytes: usize, max: usize },
    Json { message: String },
    Failed { error_type: String, error: String },
    UnexpectedResult { result_type: String },
    TooMany { what: &'static str, count: usize, max: usize },
    InvalidValue { value: String },
    InvalidTime { value: String },
}

impl std::fmt::Display for SourceError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::TooLarge { bytes, max } => {
                write!(formatter, "response is {bytes} bytes, more than {max}")
            },
            Self::Json { message } => {
                write!(formatter, "response is not the expected JSON: {message}")
            },
            Self::Failed { error_type, error } => {
                write!(formatter, "the query failed ({error_type}): {error}")
            },
            Self::UnexpectedResult { result_type } => {
                write!(formatter, "expected a vector or streams result, got {result_type:?}")
            },
            Self::TooMany { what, count, max } => {
                write!(formatter, "response holds {count} {what}, more than {max}")
            },
            Self::InvalidValue { value } => write!(formatter, "{value:?} is not a sample value"),
            Self::InvalidTime { value } => write!(formatter, "{value:?} is not an RFC 3339 time"),
        }
    }
}

impl std::error::Error for SourceError {}

#[derive(Debug, Clone, PartialEq)]
pub struct Sample {
    pub(crate) labels: std::collections::BTreeMap<String, String>,
    pub(crate) value: f64,
}

impl Sample {
    #[must_use]
    pub fn new(labels: std::collections::BTreeMap<String, String>, value: f64) -> Self {
        Self { labels, value }
    }

    #[must_use]
    pub const fn labels(&self) -> &std::collections::BTreeMap<String, String> {
        &self.labels
    }

    #[must_use]
    pub fn label(&self, name: &str) -> Option<&str> {
        self.labels.get(name).map(String::as_str)
    }

    #[must_use]
    pub const fn value(&self) -> f64 {
        self.value
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub(crate) timestamp_ns: String,
    pub(crate) line: String,
}

impl LogLine {
    #[must_use]
    pub fn line(&self) -> &str {
        &self.line
    }

    #[must_use]
    pub fn timestamp_ns(&self) -> &str {
        &self.timestamp_ns
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AlertState {
    Active,
    Suppressed,
    Unprocessed,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Alert {
    pub(crate) labels: std::collections::BTreeMap<String, String>,
    pub(crate) annotations: std::collections::BTreeMap<String, String>,
    pub(crate) starts_at: time::OffsetDateTime,
    pub(crate) generator_url: Option<String>,
    pub(crate) state: AlertState,
}

impl Alert {
    #[must_use]
    pub const fn labels(&self) -> &std::collections::BTreeMap<String, String> {
        &self.labels
    }

    #[must_use]
    pub const fn annotations(&self) -> &std::collections::BTreeMap<String, String> {
        &self.annotations
    }

    #[must_use]
    pub const fn starts_at(&self) -> time::OffsetDateTime {
        self.starts_at
    }

    #[must_use]
    pub fn generator_url(&self) -> Option<&str> {
        self.generator_url.as_deref()
    }

    #[must_use]
    pub const fn state(&self) -> AlertState {
        self.state
    }
}

#[derive(serde::Deserialize)]
struct Envelope {
    status: String,
    #[serde(default)]
    data: Option<serde_json::Value>,
    #[serde(default, rename = "errorType")]
    error_type: Option<String>,
    #[serde(default)]
    error: Option<String>,
}

#[derive(serde::Deserialize)]
struct Data {
    #[serde(rename = "resultType")]
    result_type: String,
    result: serde_json::Value,
}

#[derive(serde::Deserialize)]
struct VectorItem {
    #[serde(default)]
    metric: std::collections::BTreeMap<String, String>,
    value: (serde_json::Value, String),
}

#[derive(serde::Deserialize)]
struct StreamItem {
    #[serde(default)]
    values: Vec<(String, String)>,
}

#[derive(serde::Deserialize)]
#[serde(rename_all = "camelCase")]
struct RawAlert {
    #[serde(default)]
    labels: std::collections::BTreeMap<String, String>,
    #[serde(default)]
    annotations: std::collections::BTreeMap<String, String>,
    starts_at: String,
    #[serde(default, rename = "generatorURL")]
    generator_url: Option<String>,
    #[serde(default)]
    status: Option<RawAlertStatus>,
}

#[derive(serde::Deserialize)]
struct RawAlertStatus {
    #[serde(default)]
    state: Option<String>,
}

fn bounded(body: &[u8]) -> Result<(), SourceError> {
    if body.len() > BODY_BYTES_MAX {
        return Err(SourceError::TooLarge { bytes: body.len(), max: BODY_BYTES_MAX });
    }
    Ok(())
}

fn json<T: serde::de::DeserializeOwned>(body: &[u8]) -> Result<T, SourceError> {
    serde_json::from_slice(body).map_err(|error| SourceError::Json { message: error.to_string() })
}

fn json_value<T: serde::de::DeserializeOwned>(value: serde_json::Value) -> Result<T, SourceError> {
    serde_json::from_value(value).map_err(|error| SourceError::Json { message: error.to_string() })
}

fn data(body: &[u8]) -> Result<Data, SourceError> {
    bounded(body)?;
    let envelope: Envelope = json(body)?;
    if envelope.status != "success" {
        return Err(SourceError::Failed {
            error_type: envelope.error_type.unwrap_or_else(|| envelope.status.clone()),
            error: envelope.error.unwrap_or_default(),
        });
    }
    let Some(value) = envelope.data else {
        return Err(SourceError::Json { message: "a successful response holds data".to_owned() });
    };
    json_value(value)
}

fn check_labels(labels: &std::collections::BTreeMap<String, String>) -> Result<(), SourceError> {
    if labels.len() > LABELS_PER_SERIES_MAX {
        return Err(SourceError::TooMany {
            what: "labels on one series",
            count: labels.len(),
            max: LABELS_PER_SERIES_MAX,
        });
    }
    if let Some(value) = labels.values().find(|value| value.len() > LABEL_VALUE_MAX_BYTES) {
        return Err(SourceError::TooMany {
            what: "bytes in one label value",
            count: value.len(),
            max: LABEL_VALUE_MAX_BYTES,
        });
    }
    Ok(())
}

pub fn parse_value(text: &str) -> Result<f64, SourceError> {
    match text {
        "NaN" => Ok(f64::NAN),
        "+Inf" | "Inf" => Ok(f64::INFINITY),
        "-Inf" => Ok(f64::NEG_INFINITY),
        _ => text.parse::<f64>().map_err(|_| SourceError::InvalidValue { value: text.to_owned() }),
    }
}

pub fn parse_vector(body: &[u8]) -> Result<Vec<Sample>, SourceError> {
    let data = data(body)?;
    match data.result_type.as_str() {
        "vector" => {
            let items: Vec<VectorItem> = json_value(data.result)?;
            if items.len() > SERIES_MAX {
                return Err(SourceError::TooMany {
                    what: "series",
                    count: items.len(),
                    max: SERIES_MAX,
                });
            }
            let mut samples = Vec::with_capacity(items.len());
            for item in items {
                check_labels(&item.metric)?;
                let value = parse_value(&item.value.1)?;
                samples.push(Sample { labels: item.metric, value });
            }
            Ok(samples)
        },
        "scalar" => {
            let (_, value): (serde_json::Value, String) = json_value(data.result)?;
            Ok(vec![Sample {
                labels: std::collections::BTreeMap::new(),
                value: parse_value(&value)?,
            }])
        },
        other => Err(SourceError::UnexpectedResult { result_type: other.to_owned() }),
    }
}

pub fn parse_streams(body: &[u8]) -> Result<Vec<LogLine>, SourceError> {
    let data = data(body)?;
    if data.result_type != "streams" {
        return Err(SourceError::UnexpectedResult { result_type: data.result_type });
    }
    let items: Vec<StreamItem> = json_value(data.result)?;
    let total: usize = items.iter().map(|item| item.values.len()).sum();
    if total > LINES_MAX {
        return Err(SourceError::TooMany { what: "log lines", count: total, max: LINES_MAX });
    }
    let mut lines: Vec<LogLine> = Vec::with_capacity(total);
    for item in items {
        for (timestamp_ns, line) in item.values {
            let line = if line.len() > LINE_MAX_BYTES {
                let mut end = LINE_MAX_BYTES;
                while !line.is_char_boundary(end) {
                    end -= 1;
                }
                line[..end].to_owned()
            } else {
                line
            };
            lines.push(LogLine { timestamp_ns, line });
        }
    }
    lines.sort_by(|left, right| {
        right
            .timestamp_ns
            .len()
            .cmp(&left.timestamp_ns.len())
            .then_with(|| right.timestamp_ns.cmp(&left.timestamp_ns))
    });
    Ok(lines)
}

pub fn parse_alerts(body: &[u8]) -> Result<Vec<Alert>, SourceError> {
    bounded(body)?;
    let raw: Vec<RawAlert> = json(body)?;
    if raw.len() > ALERTS_MAX {
        return Err(SourceError::TooMany { what: "alerts", count: raw.len(), max: ALERTS_MAX });
    }
    let mut alerts = Vec::with_capacity(raw.len());
    for alert in raw {
        check_labels(&alert.labels)?;
        let starts_at = time::OffsetDateTime::parse(
            &alert.starts_at,
            &time::format_description::well_known::Rfc3339,
        )
        .map_err(|_| SourceError::InvalidTime { value: alert.starts_at.clone() })?;
        let state = match alert.status.and_then(|status| status.state).as_deref() {
            Some("suppressed") => AlertState::Suppressed,
            Some("unprocessed") => AlertState::Unprocessed,
            _ => AlertState::Active,
        };
        let annotations = alert
            .annotations
            .into_iter()
            .map(|(key, value)| (key, crate::finding::bounded_text(&value, ANNOTATION_MAX_CHARS)))
            .collect();
        alerts.push(Alert {
            labels: alert.labels,
            annotations,
            starts_at,
            generator_url: alert.generator_url.filter(|url| url.starts_with("http")),
            state,
        });
    }
    Ok(alerts)
}
