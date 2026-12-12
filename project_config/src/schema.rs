#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectConfig {
    pub project: ProjectMetadata,
    pub triggers: TriggerPolicy,
    pub fuzz_targets: Vec<FuzzTarget>,
    pub mutation_targets: Vec<MutationTarget>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ProjectMetadata {
    pub slug: String,
    pub repo_url: String,
    pub default_branch: String,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Default, PartialEq, Eq, serde::Serialize)]
pub struct TriggerPolicy {
    pub on_push: bool,
    pub on_pull_request: bool,
    pub branches: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct FuzzTarget {
    pub name: String,
    pub image: String,
    pub binary: String,
    pub nix_flake_attr: Option<String>,
    pub seed_corpus_dir: Option<String>,
    pub max_len: Option<u32>,
    pub timeout_seconds: Option<u32>,
    pub default_duration_seconds: u32,
    pub cpu_millicores: u32,
    pub memory_mib: u32,
    pub idle_eligible: bool,
    pub stop_on_crash: bool,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct MutationTarget {
    pub name: String,
    pub image: String,
    pub nix_flake_attr: Option<String>,
    pub tool: MutationTool,
    pub package: Option<String>,
    pub scope: Vec<String>,
    pub default_duration_seconds: u32,
    pub default_overrun_policy: OverrunPolicy,
    pub cpu_millicores: u32,
    pub memory_mib: u32,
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
