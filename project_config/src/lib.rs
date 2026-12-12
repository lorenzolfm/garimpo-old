mod error;
mod schema;
mod validate;

pub use crate::error::ValidationError;
pub use crate::schema::FuzzTarget;
pub use crate::schema::MutationTarget;
pub use crate::schema::MutationTool;
pub use crate::schema::OverrunPolicy;
pub use crate::schema::ProjectConfig;
pub use crate::schema::ProjectMetadata;
pub use crate::schema::TriggerPolicy;
pub use crate::validate::BRANCH_MAX_LEN;
pub use crate::validate::CONTAINER_PATH_MAX_LEN;
pub use crate::validate::CPU_MILLICORES_MAX;
pub use crate::validate::CPU_MILLICORES_MIN;
pub use crate::validate::DESCRIPTION_MAX_LEN;
pub use crate::validate::DURATION_SECONDS_MAX;
pub use crate::validate::DURATION_SECONDS_MIN;
pub use crate::validate::IMAGE_MAX_LEN;
pub use crate::validate::MAX_LEN_MAX;
pub use crate::validate::MAX_LEN_MIN;
pub use crate::validate::MEMORY_MIB_MAX;
pub use crate::validate::MEMORY_MIB_MIN;
pub use crate::validate::NIX_FLAKE_ATTR_MAX_LEN;
pub use crate::validate::PACKAGE_NAME_MAX_LEN;
pub use crate::validate::REPO_URL_MAX_LEN;
pub use crate::validate::SCOPE_ARG_MAX_LEN;
pub use crate::validate::SCOPE_ARGS_MAX;
pub use crate::validate::SLUG_MAX_LEN;
pub use crate::validate::TARGET_NAME_MAX_LEN;
pub use crate::validate::TIMEOUT_SECONDS_MAX;
pub use crate::validate::TIMEOUT_SECONDS_MIN;
pub use crate::validate::TRIGGER_BRANCHES_MAX;

pub fn parse(
    input: &str,
) -> Result<crate::schema::ProjectConfig, Vec<crate::error::ValidationError>> {
    let raw: crate::schema::RawProjectConfig = match toml::from_str(input) {
        Ok(raw) => raw,
        Err(error) => {
            return Err(vec![crate::error::ValidationError::Syntax { message: error.to_string() }]);
        },
    };
    crate::validate::validate(raw)
}
