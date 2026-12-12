#[derive(Debug)]
pub enum RunnerError {
    InvalidSpec { field: &'static str, reason: String },
    InvalidConfig { field: &'static str, reason: String },
    InvalidHandle { raw: String, reason: &'static str },
    CapacityExceeded { active: usize, max: usize },
    AlreadyExists { handle: String },
    NotFound { handle: String },
    Io { context: &'static str, source: std::io::Error },
    Http { context: &'static str, message: String },
    KubernetesApi { status: u16, reason: String, message: String },
    Tls { message: String },
    Parse { context: &'static str, message: String },
}

impl std::fmt::Display for RunnerError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidSpec { field, reason } => {
                write!(formatter, "invalid run spec field {field}: {reason}")
            },
            Self::InvalidConfig { field, reason } => {
                write!(formatter, "invalid runner config field {field}: {reason}")
            },
            Self::InvalidHandle { raw, reason } => {
                write!(formatter, "invalid job handle '{raw}': {reason}")
            },
            Self::CapacityExceeded { active, max } => {
                write!(formatter, "runner capacity exceeded: {active}/{max} jobs active")
            },
            Self::AlreadyExists { handle } => {
                write!(formatter, "job handle '{handle}' already exists")
            },
            Self::NotFound { handle } => {
                write!(formatter, "job handle '{handle}' was not found")
            },
            Self::Io { context, source } => {
                write!(formatter, "{context}: {source}")
            },
            Self::Http { context, message } => {
                write!(formatter, "{context}: {message}")
            },
            Self::KubernetesApi { status, reason, message } => {
                write!(formatter, "kubernetes api error {status} ({reason}): {message}")
            },
            Self::Tls { message } => {
                write!(formatter, "kubernetes tls configuration error: {message}")
            },
            Self::Parse { context, message } => {
                write!(formatter, "failed to parse {context}: {message}")
            },
        }
    }
}

impl std::error::Error for RunnerError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::Io { source, .. } => Some(source),
            Self::InvalidSpec { .. }
            | Self::InvalidConfig { .. }
            | Self::InvalidHandle { .. }
            | Self::CapacityExceeded { .. }
            | Self::AlreadyExists { .. }
            | Self::NotFound { .. }
            | Self::Http { .. }
            | Self::KubernetesApi { .. }
            | Self::Tls { .. }
            | Self::Parse { .. } => None,
        }
    }
}
