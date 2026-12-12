#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectConfig {
    pub(crate) project: ProjectMetadata,
    pub(crate) triggers: TriggerPolicy,
    pub(crate) fuzz_targets: Vec<FuzzTarget>,
    pub(crate) mutation_targets: Vec<MutationTarget>,
}

impl ProjectConfig {
    #[must_use]
    pub const fn project(&self) -> &ProjectMetadata {
        &self.project
    }

    #[must_use]
    pub const fn triggers(&self) -> &TriggerPolicy {
        &self.triggers
    }

    #[must_use]
    pub fn fuzz_targets(&self) -> &[FuzzTarget] {
        &self.fuzz_targets
    }

    #[must_use]
    pub fn mutation_targets(&self) -> &[MutationTarget] {
        &self.mutation_targets
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectMetadata {
    pub(crate) slug: String,
    pub(crate) repo_url: String,
    pub(crate) default_branch: String,
    pub(crate) description: Option<String>,
}

impl ProjectMetadata {
    #[must_use]
    pub fn slug(&self) -> &str {
        &self.slug
    }

    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub fn default_branch(&self) -> &str {
        &self.default_branch
    }

    #[must_use]
    pub fn description(&self) -> Option<&str> {
        self.description.as_deref()
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct TriggerPolicy {
    pub(crate) on_push: bool,
    pub(crate) on_pull_request: bool,
    pub(crate) branches: Vec<String>,
}

impl TriggerPolicy {
    #[must_use]
    pub const fn on_push(&self) -> bool {
        self.on_push
    }

    #[must_use]
    pub const fn on_pull_request(&self) -> bool {
        self.on_pull_request
    }

    #[must_use]
    pub fn branches(&self) -> &[String] {
        &self.branches
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FuzzTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) binary: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) seed_corpus_dir: Option<String>,
    pub(crate) max_len: Option<u32>,
    pub(crate) timeout_seconds: Option<u32>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
    pub(crate) idle_eligible: bool,
    pub(crate) stop_on_crash: bool,
}

impl FuzzTarget {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    #[must_use]
    pub fn binary(&self) -> &str {
        &self.binary
    }

    #[must_use]
    pub fn nix_flake_attr(&self) -> Option<&str> {
        self.nix_flake_attr.as_deref()
    }

    #[must_use]
    pub fn seed_corpus_dir(&self) -> Option<&str> {
        self.seed_corpus_dir.as_deref()
    }

    #[must_use]
    pub const fn max_len(&self) -> Option<u32> {
        self.max_len
    }

    #[must_use]
    pub const fn timeout_seconds(&self) -> Option<u32> {
        self.timeout_seconds
    }

    #[must_use]
    pub const fn default_duration_seconds(&self) -> u32 {
        self.default_duration_seconds
    }

    #[must_use]
    pub const fn cpu_millicores(&self) -> u32 {
        self.cpu_millicores
    }

    #[must_use]
    pub const fn memory_mib(&self) -> u32 {
        self.memory_mib
    }

    #[must_use]
    pub const fn idle_eligible(&self) -> bool {
        self.idle_eligible
    }

    #[must_use]
    pub const fn stop_on_crash(&self) -> bool {
        self.stop_on_crash
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MutationTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) tool: MutationTool,
    pub(crate) package: Option<String>,
    pub(crate) scope: Vec<String>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) default_overrun_policy: OverrunPolicy,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
}

impl MutationTarget {
    #[must_use]
    pub fn name(&self) -> &str {
        &self.name
    }

    #[must_use]
    pub fn image(&self) -> &str {
        &self.image
    }

    #[must_use]
    pub fn nix_flake_attr(&self) -> Option<&str> {
        self.nix_flake_attr.as_deref()
    }

    #[must_use]
    pub const fn tool(&self) -> MutationTool {
        self.tool
    }

    #[must_use]
    pub fn package(&self) -> Option<&str> {
        self.package.as_deref()
    }

    #[must_use]
    pub fn scope(&self) -> &[String] {
        &self.scope
    }

    #[must_use]
    pub const fn default_duration_seconds(&self) -> u32 {
        self.default_duration_seconds
    }

    #[must_use]
    pub const fn default_overrun_policy(&self) -> OverrunPolicy {
        self.default_overrun_policy
    }

    #[must_use]
    pub const fn cpu_millicores(&self) -> u32 {
        self.cpu_millicores
    }

    #[must_use]
    pub const fn memory_mib(&self) -> u32 {
        self.memory_mib
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum MutationTool {
    CargoMutants,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum OverrunPolicy {
    KillAtEnd,
    AllowOverrun,
    PushNext,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawProjectConfig {
    pub(crate) project: RawProjectMetadata,
    #[serde(default)]
    pub(crate) triggers: RawTriggerPolicy,
    #[serde(default)]
    pub(crate) fuzz_targets: Vec<RawFuzzTarget>,
    #[serde(default)]
    pub(crate) mutation_targets: Vec<RawMutationTarget>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawProjectMetadata {
    pub(crate) slug: String,
    pub(crate) repo_url: String,
    pub(crate) default_branch: String,
    pub(crate) description: Option<String>,
}

#[derive(Debug, Default, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawTriggerPolicy {
    #[serde(default)]
    pub(crate) on_push: bool,
    #[serde(default)]
    pub(crate) on_pull_request: bool,
    #[serde(default)]
    pub(crate) branches: Vec<String>,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawFuzzTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) binary: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) seed_corpus_dir: Option<String>,
    pub(crate) max_len: Option<u32>,
    pub(crate) timeout_seconds: Option<u32>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
    #[serde(default)]
    pub(crate) idle_eligible: bool,
    #[serde(default = "default_stop_on_crash")]
    pub(crate) stop_on_crash: bool,
}

#[derive(Debug, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(crate) struct RawMutationTarget {
    pub(crate) name: String,
    pub(crate) image: String,
    pub(crate) nix_flake_attr: Option<String>,
    pub(crate) tool: MutationTool,
    pub(crate) package: Option<String>,
    #[serde(default)]
    pub(crate) scope: Vec<String>,
    pub(crate) default_duration_seconds: u32,
    pub(crate) default_overrun_policy: OverrunPolicy,
    pub(crate) cpu_millicores: u32,
    pub(crate) memory_mib: u32,
}

const fn default_stop_on_crash() -> bool {
    true
}
