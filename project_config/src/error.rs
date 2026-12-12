#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParseError {
    errors: Vec<ValidationError>,
}

impl ParseError {
    pub(crate) fn new(errors: Vec<ValidationError>) -> Self {
        assert!(!errors.is_empty(), "parse error must contain at least one validation error");
        Self { errors }
    }

    pub(crate) fn single(error: ValidationError) -> Self {
        Self::new(vec![error])
    }

    #[must_use]
    pub fn into_vec(self) -> Vec<ValidationError> {
        self.errors
    }
}

impl std::ops::Deref for ParseError {
    type Target = [ValidationError];

    fn deref(&self) -> &Self::Target {
        &self.errors
    }
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        assert!(!self.errors.is_empty(), "parse error must contain at least one validation error");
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
    ConfigTooLarge { bytes: usize, max: usize },
    Syntax { message: String },
    InvalidSlug { value: String },
    InvalidRepoUrl { value: String },
    InvalidDefaultBranch { value: String },
    InvalidDescription,
    InvalidTriggerBranch { path: String, value: String },
    DuplicateTriggerBranch { path: String, branch: String },
    TooManyTriggerBranches { count: usize, max: usize },
    NoTargets,
    TooManyTargets { count: usize, max: usize },
    DuplicateTargetName { path: String, name: String },
    InvalidTargetName { path: String, value: String },
    InvalidImage { path: String, value: String },
    InvalidBinaryPath { path: String, value: String },
    InvalidSeedCorpusDir { path: String, value: String },
    InvalidNixFlakeAttr { path: String, value: String },
    InvalidPackageName { path: String, value: String },
    InvalidScopeArg { path: String, value: String },
    TooManyScopeArgs { path: String, count: usize, max: usize },
    OutOfBounds { path: String, value: u32, min: u32, max: u32 },
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ConfigTooLarge { bytes, max } => {
                write!(formatter, "garimpo.toml is {bytes} bytes, exceeding maximum {max}")
            },
            Self::Syntax { message } => write!(formatter, "invalid garimpo.toml: {message}"),
            Self::InvalidSlug { value } => write!(
                formatter,
                "project.slug {value:?} must be 1..={} kebab-case ASCII characters",
                crate::validate::SLUG_MAX_LEN,
            ),
            Self::InvalidRepoUrl { value } => {
                write!(formatter, "project.repo_url {value:?} must be a valid https:// URL")
            },
            Self::InvalidDefaultBranch { value } => {
                write!(formatter, "project.default_branch {value:?} must be a valid branch name")
            },
            Self::InvalidDescription => write!(
                formatter,
                "project.description must be non-blank and at most {} bytes",
                crate::validate::DESCRIPTION_MAX_LEN,
            ),
            Self::InvalidTriggerBranch { path, value } => {
                write!(formatter, "{path} {value:?} must be a valid branch name")
            },
            Self::DuplicateTriggerBranch { path, branch } => {
                write!(formatter, "{path} duplicates trigger branch {branch:?}")
            },
            Self::TooManyTriggerBranches { count, max } => {
                write!(formatter, "triggers.branches has {count} entries, exceeding maximum {max}")
            },
            Self::NoTargets => formatter.write_str(
                "config must declare at least one fuzz_targets or mutation_targets entry",
            ),
            Self::TooManyTargets { count, max } => {
                write!(formatter, "config declares {count} targets, exceeding maximum {max}")
            },
            Self::DuplicateTargetName { path, name } => {
                write!(formatter, "{path} duplicates target name {name:?}")
            },
            Self::InvalidTargetName { path, value } => write!(
                formatter,
                "{path} {value:?} must be 1..={} lowercase ASCII identifier/kebab/snake chars",
                crate::validate::TARGET_NAME_MAX_LEN,
            ),
            Self::InvalidImage { path, value } => {
                write!(formatter, "{path} {value:?} must be a valid OCI image reference")
            },
            Self::InvalidBinaryPath { path, value } => {
                write!(formatter, "{path} {value:?} must be an absolute container file path")
            },
            Self::InvalidSeedCorpusDir { path, value } => {
                write!(formatter, "{path} {value:?} must be an absolute container directory path")
            },
            Self::InvalidNixFlakeAttr { path, value } => {
                write!(formatter, "{path} {value:?} must be a valid Nix flake attribute")
            },
            Self::InvalidPackageName { path, value } => {
                write!(formatter, "{path} {value:?} must be a valid Cargo package name")
            },
            Self::InvalidScopeArg { path, value } => {
                write!(formatter, "{path} {value:?} must be a non-blank scope argument")
            },
            Self::TooManyScopeArgs { path, count, max } => {
                write!(formatter, "{path} has {count} entries, exceeding maximum {max}")
            },
            Self::OutOfBounds { path, value, min, max } => {
                write!(formatter, "{path} value {value} is outside allowed range {min}..={max}")
            },
        }
    }
}

impl std::error::Error for ValidationError {}
