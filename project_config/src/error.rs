#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ValidationError {
    Syntax { message: String },
    InvalidSlug { value: String },
    InvalidRepoUrl { value: String },
    InvalidDefaultBranch { value: String },
    InvalidDescription,
    InvalidTriggerBranch { path: String, value: String },
    DuplicateTriggerBranch { branch: String },
    TooManyTriggerBranches { count: usize, max: usize },
    NoTargets,
    DuplicateTargetName { name: String },
    InvalidTargetName { path: String, value: String },
    InvalidImage { path: String, value: String },
    InvalidBinaryPath { path: String, value: String },
    InvalidSeedCorpusDir { path: String, value: String },
    InvalidNixFlakeAttr { path: String, value: String },
    InvalidPackageName { path: String, value: String },
    InvalidScopeArg { path: String, value: String },
    TooManyScopeArgs { path: String, count: usize, max: usize },
    OutOfBounds { path: String, value: u64, min: u64, max: u64 },
}

impl std::fmt::Display for ValidationError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Syntax { message } => write!(formatter, "invalid garimpo.toml: {message}"),
            Self::InvalidSlug { value } => write!(
                formatter,
                "project.slug {value:?} must be 1..=64 kebab-case ASCII characters"
            ),
            Self::InvalidRepoUrl { value } => {
                write!(formatter, "project.repo_url {value:?} must be a valid https:// URL")
            },
            Self::InvalidDefaultBranch { value } => {
                write!(formatter, "project.default_branch {value:?} must be a valid branch name")
            },
            Self::InvalidDescription => {
                formatter.write_str("project.description must be non-blank and at most 512 chars")
            },
            Self::InvalidTriggerBranch { path, value } => {
                write!(formatter, "{path} {value:?} must be a valid branch name")
            },
            Self::DuplicateTriggerBranch { branch } => {
                write!(formatter, "triggers.branches contains duplicate branch {branch:?}")
            },
            Self::TooManyTriggerBranches { count, max } => {
                write!(formatter, "triggers.branches has {count} entries, exceeding maximum {max}")
            },
            Self::NoTargets => formatter.write_str(
                "config must declare at least one fuzz_targets or mutation_targets entry",
            ),
            Self::DuplicateTargetName { name } => {
                write!(formatter, "duplicate target name {name:?}")
            },
            Self::InvalidTargetName { path, value } => write!(
                formatter,
                "{path} {value:?} must be 1..=64 lowercase ASCII identifier/kebab/snake chars"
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
                write!(formatter, "{path} {value:?} must be a non-empty Nix flake attribute")
            },
            Self::InvalidPackageName { path, value } => {
                write!(formatter, "{path} {value:?} must be a valid Cargo package name")
            },
            Self::InvalidScopeArg { path, value } => {
                write!(formatter, "{path} {value:?} must be a non-empty scope argument")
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
