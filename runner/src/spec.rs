pub const DEFAULT_DATA_MOUNT_PATH: &str = "/data";
pub const LOG_READ_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_MAX_CONCURRENT_JOBS: usize = 2;
pub const DEFAULT_MAX_CPU_MILLICORES: u32 = 6_000;
pub const DEFAULT_MAX_MEMORY_MIB: u32 = 8_192;
pub const DEFAULT_MAX_DEADLINE_SECONDS: u32 = 86_400;

const DNS_LABEL_MAX_LEN: usize = 63;

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum RunKind {
    Fuzz,
    Mutation,
}

impl RunKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Fuzz => "fuzz",
            Self::Mutation => "mutation",
        }
    }
}

impl std::fmt::Display for RunKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct ResourceBudget {
    pub max_concurrent_jobs: usize,
    pub max_cpu_millicores: u32,
    pub max_memory_mib: u32,
    pub max_deadline_seconds: u32,
}

impl Default for ResourceBudget {
    fn default() -> Self {
        Self {
            max_concurrent_jobs: DEFAULT_MAX_CONCURRENT_JOBS,
            max_cpu_millicores: DEFAULT_MAX_CPU_MILLICORES,
            max_memory_mib: DEFAULT_MAX_MEMORY_MIB,
            max_deadline_seconds: DEFAULT_MAX_DEADLINE_SECONDS,
        }
    }
}

impl ResourceBudget {
    pub fn validate(&self) -> Result<(), crate::error::RunnerError> {
        if self.max_concurrent_jobs == 0 {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "max_concurrent_jobs",
                reason: "must be at least 1".to_owned(),
            });
        }
        if self.max_cpu_millicores == 0 {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "max_cpu_millicores",
                reason: "must be greater than 0".to_owned(),
            });
        }
        if self.max_memory_mib == 0 {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "max_memory_mib",
                reason: "must be greater than 0".to_owned(),
            });
        }
        if self.max_deadline_seconds == 0 {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "max_deadline_seconds",
                reason: "must be greater than 0".to_owned(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct RunSpec {
    pub run_id: uuid::Uuid,
    pub project_slug: String,
    pub target_name: String,
    pub kind: RunKind,
    pub image: String,
    pub command: Vec<String>,
    pub args: Vec<String>,
    pub env: std::collections::BTreeMap<String, String>,
    pub commit_ref: String,
    pub cpu_millicores: u32,
    pub memory_mib: u32,
    pub deadline_seconds: u32,
    pub data_mount_path: String,
}

impl RunSpec {
    pub fn validate_common(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        if self.project_slug.trim().is_empty() {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "project_slug",
                reason: "must not be empty".to_owned(),
            });
        }
        if self.target_name.trim().is_empty() {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "target_name",
                reason: "must not be empty".to_owned(),
            });
        }
        if self.cpu_millicores == 0 || self.cpu_millicores > budget.max_cpu_millicores {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "cpu_millicores",
                reason: format!(
                    "must be between 1 and {} (got {})",
                    budget.max_cpu_millicores, self.cpu_millicores,
                ),
            });
        }
        if self.memory_mib == 0 || self.memory_mib > budget.max_memory_mib {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "memory_mib",
                reason: format!(
                    "must be between 1 and {} (got {})",
                    budget.max_memory_mib, self.memory_mib,
                ),
            });
        }
        if self.deadline_seconds == 0 || self.deadline_seconds > budget.max_deadline_seconds {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "deadline_seconds",
                reason: format!(
                    "must be between 1 and {} (got {})",
                    budget.max_deadline_seconds, self.deadline_seconds,
                ),
            });
        }
        if !self.data_mount_path.starts_with('/')
            || self.data_mount_path.contains('\0')
            || self.data_mount_path.split('/').any(|segment| segment == "..")
        {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "data_mount_path",
                reason: "must be a clean absolute path".to_owned(),
            });
        }
        for part in &self.command {
            if part.contains('\0') {
                return Err(crate::error::RunnerError::InvalidSpec {
                    field: "command",
                    reason: "must not contain NUL bytes".to_owned(),
                });
            }
        }
        for arg in &self.args {
            if arg.contains('\0') {
                return Err(crate::error::RunnerError::InvalidSpec {
                    field: "args",
                    reason: "must not contain NUL bytes".to_owned(),
                });
            }
        }
        for (key, value) in &self.env {
            if key.is_empty() || key.contains('=') || key.contains('\0') {
                return Err(crate::error::RunnerError::InvalidSpec {
                    field: "env",
                    reason: format!("invalid environment key '{key}'"),
                });
            }
            if value.contains('\0') {
                return Err(crate::error::RunnerError::InvalidSpec {
                    field: "env",
                    reason: format!("environment value for '{key}' contains NUL byte"),
                });
            }
        }
        Ok(())
    }

    pub fn validate_for_k8s(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        self.validate_common(budget)?;
        if self.image.trim().is_empty() || self.image.chars().any(char::is_whitespace) {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "image",
                reason: "must be a non-empty container image reference without whitespace"
                    .to_owned(),
            });
        }
        Ok(())
    }

    pub fn validate_for_local(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        self.validate_common(budget)?;
        let Some(program) = self.command.first() else {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: "local runner requires a non-empty command".to_owned(),
            });
        };
        if program.trim().is_empty() {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: "program name must not be empty".to_owned(),
            });
        }
        Ok(())
    }
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(transparent)]
pub struct JobHandle(String);

impl JobHandle {
    #[must_use]
    pub fn for_run(run_id: uuid::Uuid) -> Self {
        Self(format!("garimpo-{}", run_id.simple()))
    }

    pub fn parse(raw: &str) -> Result<Self, crate::error::RunnerError> {
        validate_dns_label(raw).map_err(|reason| crate::error::RunnerError::InvalidHandle {
            raw: raw.to_owned(),
            reason,
        })?;
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        self.0.as_str()
    }
}

impl std::fmt::Display for JobHandle {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl<'de> serde::Deserialize<'de> for JobHandle {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

pub(crate) fn validate_dns_label(raw: &str) -> Result<(), &'static str> {
    if raw.is_empty() {
        return Err("must not be empty");
    }
    if raw.len() > DNS_LABEL_MAX_LEN {
        return Err("must be at most 63 characters");
    }
    let bytes = raw.as_bytes();
    let Some(&first) = bytes.first() else {
        return Err("must not be empty");
    };
    let Some(&last) = bytes.last() else {
        return Err("must not be empty");
    };
    if !is_lower_alnum(first) || !is_lower_alnum(last) {
        return Err("must start and end with a lowercase ASCII letter or digit");
    }
    if !bytes.iter().all(|&byte| is_lower_alnum(byte) || byte == b'-') {
        return Err("must contain only lowercase ASCII letters, digits, or '-'");
    }
    Ok(())
}

const fn is_lower_alnum(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum JobState {
    Pending,
    Running,
    Succeeded,
    Failed { exit_code: Option<i32>, reason: String },
    TimedOut,
    Cancelled,
}

impl JobState {
    #[must_use]
    pub const fn is_terminal(&self) -> bool {
        matches!(self, Self::Succeeded | Self::Failed { .. } | Self::TimedOut | Self::Cancelled)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct LogChunk {
    pub bytes: Vec<u8>,
    pub next_offset: u64,
    pub complete: bool,
}

impl LogChunk {
    #[must_use]
    pub fn text_lossy(&self) -> std::borrow::Cow<'_, str> {
        String::from_utf8_lossy(&self.bytes)
    }
}

#[async_trait::async_trait]
pub trait Runner: Send + Sync {
    async fn submit(&self, spec: &RunSpec) -> Result<JobHandle, crate::error::RunnerError>;

    async fn poll(&self, handle: &JobHandle) -> Result<JobState, crate::error::RunnerError>;

    async fn cancel(&self, handle: &JobHandle) -> Result<(), crate::error::RunnerError>;

    async fn read_logs(
        &self,
        handle: &JobHandle,
        offset: u64,
        max_bytes: usize,
    ) -> Result<LogChunk, crate::error::RunnerError>;
}

#[cfg(test)]
mod tests {
    #[test]
    fn job_handle_for_run_is_valid_rfc1123_dns_label() {
        let id = uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab);
        let handle = crate::spec::JobHandle::for_run(id);
        assert_eq!(handle.as_str(), "garimpo-0193a1b2c3d4700080000123456789ab");
        assert!(handle.as_str().len() <= 63);
        let parsed = crate::spec::JobHandle::parse(handle.as_str()).unwrap();
        assert_eq!(parsed, handle);
    }

    #[test]
    fn job_handle_rejects_invalid_dns_labels() {
        for bad in ["", "UpperCase", "-leading", "trailing-", "has_underscore", "has.dot"] {
            assert!(crate::spec::JobHandle::parse(bad).is_err(), "{bad}");
        }
        let too_long = "a".repeat(64);
        assert!(crate::spec::JobHandle::parse(&too_long).is_err());
        let max_len = "a".repeat(63);
        assert!(crate::spec::JobHandle::parse(&max_len).is_ok());
    }

    #[test]
    fn job_state_terminal_classification_is_exact() {
        assert!(!crate::spec::JobState::Pending.is_terminal());
        assert!(!crate::spec::JobState::Running.is_terminal());
        assert!(crate::spec::JobState::Succeeded.is_terminal());
        assert!(
            crate::spec::JobState::Failed { exit_code: Some(1), reason: "Error".to_owned() }
                .is_terminal()
        );
        assert!(crate::spec::JobState::TimedOut.is_terminal());
        assert!(crate::spec::JobState::Cancelled.is_terminal());
    }
}
