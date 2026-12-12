pub const DEFAULT_DATA_MOUNT_PATH: &str = "/data";
pub const LOG_READ_MAX_BYTES: usize = 4 * 1024 * 1024;
pub const DEFAULT_MAX_CONCURRENT_JOBS: std::num::NonZeroU32 = nonzero_u32(2);
pub const DEFAULT_MAX_CPU_MILLICORES: std::num::NonZeroU32 = nonzero_u32(6_000);
pub const DEFAULT_MAX_MEMORY_MIB: std::num::NonZeroU32 = nonzero_u32(8_192);
pub const DEFAULT_MAX_DEADLINE_SECONDS: std::num::NonZeroU32 = nonzero_u32(86_400);

pub const COMMAND_PARTS_MAX: usize = 256;
pub const ARGS_MAX: usize = 1_024;
pub const ENV_VARS_MAX: usize = 256;
pub const METADATA_VALUE_BYTES_MAX: usize = 256;
pub const IMAGE_BYTES_MAX: usize = 512;
pub const DATA_MOUNT_PATH_BYTES_MAX: usize = 256;
pub const ENV_KEY_BYTES_MAX: usize = 128;
pub const ENV_VALUE_BYTES_MAX: usize = 16 * 1024;

const DNS_LABEL_MAX_LEN: usize = 63;
const DNS_SUBDOMAIN_MAX_LEN: usize = 253;
const JOB_HANDLE_PREFIX: &str = "garimpo-";
const UUID_SIMPLE_HEX_LEN: usize = 32;

const RESERVED_ENV_KEYS: [&str; 8] = [
    "GARIMPO_RUN_ID",
    "GARIMPO_PROJECT",
    "GARIMPO_TARGET",
    "GARIMPO_KIND",
    "GARIMPO_COMMIT_REF",
    "GARIMPO_DATA_DIR",
    "TMPDIR",
    "HOME",
];

const _: () = assert!(LOG_READ_MAX_BYTES > 0);
const _: () = assert!(DNS_LABEL_MAX_LEN == 63);
const _: () = assert!(DNS_SUBDOMAIN_MAX_LEN == 253);
const _: () = assert!(JOB_HANDLE_PREFIX.len() + UUID_SIMPLE_HEX_LEN <= DNS_LABEL_MAX_LEN);
const _: () = assert!(COMMAND_PARTS_MAX > 0);
const _: () = assert!(ARGS_MAX > 0);
const _: () = assert!(ENV_VARS_MAX > 0);

pub(crate) const fn nonzero_u32(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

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
    pub max_concurrent_jobs: std::num::NonZeroU32,
    pub max_cpu_millicores: std::num::NonZeroU32,
    pub max_memory_mib: std::num::NonZeroU32,
    pub max_deadline_seconds: std::num::NonZeroU32,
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
    pub cpu_millicores: std::num::NonZeroU32,
    pub memory_mib: std::num::NonZeroU32,
    pub deadline_seconds: std::num::NonZeroU32,
    pub data_mount_path: String,
}

impl RunSpec {
    pub fn validate_common(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        validate_metadata_field("project_slug", &self.project_slug, false)?;
        validate_metadata_field("target_name", &self.target_name, false)?;
        validate_metadata_field("commit_ref", &self.commit_ref, true)?;

        if self.cpu_millicores > budget.max_cpu_millicores {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "cpu_millicores",
                reason: format!(
                    "must be at most {} (got {})",
                    budget.max_cpu_millicores, self.cpu_millicores,
                ),
            });
        }
        if self.memory_mib > budget.max_memory_mib {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "memory_mib",
                reason: format!(
                    "must be at most {} (got {})",
                    budget.max_memory_mib, self.memory_mib,
                ),
            });
        }
        if self.deadline_seconds > budget.max_deadline_seconds {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "deadline_seconds",
                reason: format!(
                    "must be at most {} (got {})",
                    budget.max_deadline_seconds, self.deadline_seconds,
                ),
            });
        }

        validate_data_mount_path(&self.data_mount_path)?;
        validate_command_and_args(&self.command, &self.args)?;
        validate_env_map(&self.env)?;

        assert!(self.cpu_millicores <= budget.max_cpu_millicores);
        assert!(self.memory_mib <= budget.max_memory_mib);
        assert!(self.deadline_seconds <= budget.max_deadline_seconds);
        Ok(())
    }

    pub fn validate_for_k8s(
        &self,
        budget: &ResourceBudget,
    ) -> Result<(), crate::error::RunnerError> {
        self.validate_common(budget)?;
        if self.image.len() > IMAGE_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "image",
                reason: format!("must be at most {IMAGE_BYTES_MAX} bytes"),
            });
        }
        if self.image.trim().is_empty()
            || self.image.chars().any(|ch| ch.is_whitespace() || ch.is_control())
        {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "image",
                reason: "must be a non-empty container image reference without whitespace or \
                         control characters"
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

fn validate_metadata_field(
    field: &'static str,
    value: &str,
    allow_empty: bool,
) -> Result<(), crate::error::RunnerError> {
    if !allow_empty && value.trim().is_empty() {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not be empty".to_owned(),
        });
    }
    if value.len() > METADATA_VALUE_BYTES_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: format!("must be at most {METADATA_VALUE_BYTES_MAX} bytes"),
        });
    }
    if value.chars().any(char::is_control) {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not contain control characters".to_owned(),
        });
    }
    Ok(())
}

pub(crate) fn validate_data_mount_path(path: &str) -> Result<(), crate::error::RunnerError> {
    if !path.starts_with('/') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must be an absolute path starting with '/'".to_owned(),
        });
    }
    if path.len() > DATA_MOUNT_PATH_BYTES_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: format!("must be at most {DATA_MOUNT_PATH_BYTES_MAX} bytes"),
        });
    }
    if path.chars().any(|ch| ch.is_control() || ch.is_whitespace()) {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must not contain control characters or whitespace".to_owned(),
        });
    }
    if path == "/" {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must not mount over root '/'".to_owned(),
        });
    }
    if path == "/tmp" || path.starts_with("/tmp/") {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "data_mount_path",
            reason: "must not collide with '/tmp' emptyDir mount".to_owned(),
        });
    }
    let remainder = path.strip_prefix('/').unwrap_or("");
    for segment in remainder.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "data_mount_path",
                reason: "must be a normalized absolute path without '.', '..', or empty segments"
                    .to_owned(),
            });
        }
    }
    assert!(path.starts_with('/'));
    assert_ne!(path, "/");
    assert_ne!(path, "/tmp");
    assert!(!path.starts_with("/tmp/"));
    Ok(())
}

fn validate_command_and_args(
    command: &[String],
    args: &[String],
) -> Result<(), crate::error::RunnerError> {
    if command.len() > COMMAND_PARTS_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "command",
            reason: format!("must have at most {COMMAND_PARTS_MAX} elements"),
        });
    }
    for part in command {
        if part.contains('\0') {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "command",
                reason: "must not contain NUL bytes".to_owned(),
            });
        }
    }
    if args.len() > ARGS_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "args",
            reason: format!("must have at most {ARGS_MAX} elements"),
        });
    }
    for arg in args {
        if arg.contains('\0') {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "args",
                reason: "must not contain NUL bytes".to_owned(),
            });
        }
    }
    Ok(())
}

fn validate_env_map(
    env: &std::collections::BTreeMap<String, String>,
) -> Result<(), crate::error::RunnerError> {
    if env.len() > ENV_VARS_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "env",
            reason: format!("must have at most {ENV_VARS_MAX} entries"),
        });
    }
    for (key, value) in env {
        if key.is_empty()
            || key.len() > ENV_KEY_BYTES_MAX
            || key.contains('=')
            || key.chars().any(char::is_control)
        {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!("invalid environment key '{key}'"),
            });
        }
        if is_reserved_env_key(key) {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!("environment key '{key}' is reserved by the runner"),
            });
        }
        if value.len() > ENV_VALUE_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "env",
                reason: format!(
                    "environment value for '{key}' exceeds {ENV_VALUE_BYTES_MAX} bytes"
                ),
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

#[must_use]
pub(crate) fn is_reserved_env_key(key: &str) -> bool {
    RESERVED_ENV_KEYS.contains(&key)
}

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd, serde::Serialize)]
#[serde(transparent)]
pub struct JobHandle(String);

impl JobHandle {
    #[must_use]
    pub fn for_run(run_id: uuid::Uuid) -> Self {
        let raw = format!("{JOB_HANDLE_PREFIX}{}", run_id.simple());
        assert_eq!(raw.len(), JOB_HANDLE_PREFIX.len() + UUID_SIMPLE_HEX_LEN);
        assert!(validate_dns_label(&raw).is_ok());
        Self(raw)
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
    let bytes = raw.as_bytes();
    let Some(&first) = bytes.first() else {
        return Err("must not be empty");
    };
    let Some(&last) = bytes.last() else {
        return Err("must not be empty");
    };
    if bytes.len() > DNS_LABEL_MAX_LEN {
        return Err("must be at most 63 characters");
    }
    if !is_lower_alnum(first) || !is_lower_alnum(last) {
        return Err("must start and end with a lowercase ASCII letter or digit");
    }
    if !bytes.iter().all(|&byte| is_lower_alnum(byte) || byte == b'-') {
        return Err("must contain only lowercase ASCII letters, digits, or '-'");
    }
    Ok(())
}

pub(crate) fn validate_dns_subdomain(raw: &str) -> Result<(), &'static str> {
    if raw.is_empty() {
        return Err("must not be empty");
    }
    if raw.len() > DNS_SUBDOMAIN_MAX_LEN {
        return Err("must be at most 253 characters");
    }
    for label in raw.split('.') {
        validate_dns_label(label)?;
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
    fn dns_subdomain_validation_accepts_nodes_and_pods_and_rejects_traversal() {
        for good in ["homelab-2", "garimpo-abc123-xyz99", "node.cluster.local"] {
            assert!(crate::spec::validate_dns_subdomain(good).is_ok(), "{good}");
        }
        for bad in ["", "../secrets", "pod/log", "pod?x=1", "a..b", ".leading", "trailing.", "A.b"]
        {
            assert!(crate::spec::validate_dns_subdomain(bad).is_err(), "{bad}");
        }
        let max_subdomain =
            format!("{}.{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(61));
        assert_eq!(max_subdomain.len(), 253);
        assert!(crate::spec::validate_dns_subdomain(&max_subdomain).is_ok());
        let too_long =
            format!("{}.{}.{}.{}", "a".repeat(63), "b".repeat(63), "c".repeat(63), "d".repeat(62));
        assert_eq!(too_long.len(), 254);
        assert!(crate::spec::validate_dns_subdomain(&too_long).is_err());
    }

    #[test]
    fn data_mount_path_rejects_root_tmp_and_unnormalized_paths() {
        for good in ["/data", "/var/lib/garimpo", "/mnt/corpus-1"] {
            assert!(crate::spec::validate_data_mount_path(good).is_ok(), "{good}");
        }
        let max_path = format!("/{}", "a".repeat(255));
        assert_eq!(max_path.len(), 256);
        assert!(crate::spec::validate_data_mount_path(&max_path).is_ok());
        let too_long_path = format!("/{}", "a".repeat(256));
        assert_eq!(too_long_path.len(), 257);
        assert!(crate::spec::validate_data_mount_path(&too_long_path).is_err());
        for bad in [
            "",
            "relative",
            "/",
            "/tmp",
            "/tmp/sub",
            "/data/",
            "//data",
            "/data/.",
            "/data/../etc",
            "/data\0evil",
            "/data with space",
        ] {
            assert!(crate::spec::validate_data_mount_path(bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn display_formats_run_kind_and_job_handle() {
        assert_eq!(format!("{}", crate::spec::RunKind::Fuzz), "fuzz");
        assert_eq!(format!("{}", crate::spec::RunKind::Mutation), "mutation");
        let handle = crate::spec::JobHandle::for_run(uuid::Uuid::from_u128(1));
        assert_eq!(format!("{handle}"), handle.as_str());
    }

    #[test]
    fn run_spec_validation_enforces_exact_resource_metadata_command_and_env_bounds() {
        let budget = crate::spec::ResourceBudget::default();
        let base = crate::spec::RunSpec {
            run_id: uuid::Uuid::from_u128(1),
            project_slug: "elo".to_owned(),
            target_name: "cbor".to_owned(),
            kind: crate::spec::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo:main".to_owned(),
            command: vec!["/bin/true".to_owned()],
            args: Vec::new(),
            env: std::collections::BTreeMap::new(),
            commit_ref: String::new(),
            cpu_millicores: budget.max_cpu_millicores,
            memory_mib: budget.max_memory_mib,
            deadline_seconds: budget.max_deadline_seconds,
            data_mount_path: "/data".to_owned(),
        };
        assert!(base.validate_for_k8s(&budget).is_ok());
        assert!(base.validate_for_local(&budget).is_ok());

        let mut over_cpu = base.clone();
        over_cpu.cpu_millicores =
            std::num::NonZeroU32::new(budget.max_cpu_millicores.get() + 1).unwrap();
        assert!(over_cpu.validate_common(&budget).is_err());

        let mut over_mem = base.clone();
        over_mem.memory_mib = std::num::NonZeroU32::new(budget.max_memory_mib.get() + 1).unwrap();
        assert!(over_mem.validate_common(&budget).is_err());

        let mut over_deadline = base.clone();
        over_deadline.deadline_seconds =
            std::num::NonZeroU32::new(budget.max_deadline_seconds.get() + 1).unwrap();
        assert!(over_deadline.validate_common(&budget).is_err());

        let mut max_image = base.clone();
        max_image.image = "a".repeat(512);
        assert!(max_image.validate_for_k8s(&budget).is_ok());
        max_image.image.push('a');
        assert!(max_image.validate_for_k8s(&budget).is_err());

        let mut empty_slug = base.clone();
        empty_slug.project_slug = "   ".to_owned();
        assert!(empty_slug.validate_common(&budget).is_err());

        let mut max_meta = base.clone();
        max_meta.project_slug = "a".repeat(256);
        assert!(max_meta.validate_common(&budget).is_ok());
        max_meta.project_slug.push('a');
        assert!(max_meta.validate_common(&budget).is_err());

        let mut ctrl_meta = base.clone();
        ctrl_meta.target_name = "bad\nname".to_owned();
        assert!(ctrl_meta.validate_common(&budget).is_err());

        let mut max_cmd = base.clone();
        max_cmd.command = vec!["arg".to_owned(); 256];
        assert!(max_cmd.validate_common(&budget).is_ok());
        max_cmd.command.push("extra".to_owned());
        assert!(max_cmd.validate_common(&budget).is_err());

        let mut nul_cmd = base.clone();
        nul_cmd.command = vec!["bad\0cmd".to_owned()];
        assert!(nul_cmd.validate_common(&budget).is_err());

        let mut max_args = base.clone();
        max_args.args = vec!["a".to_owned(); 1_024];
        assert!(max_args.validate_common(&budget).is_ok());
        max_args.args.push("extra".to_owned());
        assert!(max_args.validate_common(&budget).is_err());

        let mut nul_args = base.clone();
        nul_args.args = vec!["bad\0arg".to_owned()];
        assert!(nul_args.validate_common(&budget).is_err());

        let mut max_env_count = base.clone();
        for index in 0..256 {
            max_env_count.env.insert(format!("KEY_{index}"), "v".to_owned());
        }
        assert!(max_env_count.validate_common(&budget).is_ok());
        max_env_count.env.insert("KEY_256".to_owned(), "v".to_owned());
        assert!(max_env_count.validate_common(&budget).is_err());

        let mut max_env_key = base.clone();
        max_env_key.env.insert("K".repeat(128), "v".to_owned());
        assert!(max_env_key.validate_common(&budget).is_ok());
        let mut over_env_key = base.clone();
        over_env_key.env.insert("K".repeat(129), "v".to_owned());
        assert!(over_env_key.validate_common(&budget).is_err());

        for bad_key in ["", "A=B", "A\nB"] {
            let mut bad_env = base.clone();
            bad_env.env.insert(bad_key.to_owned(), "v".to_owned());
            assert!(bad_env.validate_common(&budget).is_err(), "{bad_key:?}");
        }

        let mut max_env_val = base.clone();
        max_env_val.env.insert("BIG".to_owned(), "v".repeat(16 * 1024));
        assert!(max_env_val.validate_common(&budget).is_ok());
        let mut over_env_val = base.clone();
        over_env_val.env.insert("BIG".to_owned(), "v".repeat(16 * 1024 + 1));
        assert!(over_env_val.validate_common(&budget).is_err());

        let mut nul_env_val = base.clone();
        nul_env_val.env.insert("NUL".to_owned(), "bad\0val".to_owned());
        assert!(nul_env_val.validate_common(&budget).is_err());
    }

    #[test]
    fn resource_budget_deserialization_rejects_zero_values() {
        let json = r#"{
            "max_concurrent_jobs": 0,
            "max_cpu_millicores": 6000,
            "max_memory_mib": 8192,
            "max_deadline_seconds": 86400
        }"#;
        assert!(serde_json::from_str::<crate::spec::ResourceBudget>(json).is_err());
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
