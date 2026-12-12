pub const SLUG_MAX_LEN: usize = 64;
pub const TARGET_NAME_MAX_LEN: usize = 64;
pub const PACKAGE_NAME_MAX_LEN: usize = 64;
pub const DESCRIPTION_MAX_LEN: usize = 512;
pub const BRANCH_MAX_LEN: usize = 255;
pub const REPO_URL_MAX_LEN: usize = 2_048;
pub const IMAGE_MAX_LEN: usize = 512;
pub const CONTAINER_PATH_MAX_LEN: usize = 512;
pub const NIX_FLAKE_ATTR_MAX_LEN: usize = 256;
pub const SCOPE_ARG_MAX_LEN: usize = 256;
pub const SCOPE_ARGS_MAX: usize = 64;
pub const TRIGGER_BRANCHES_MAX: usize = 32;

pub const CPU_MILLICORES_MIN: u32 = 100;
pub const CPU_MILLICORES_MAX: u32 = 16_000;
pub const MEMORY_MIB_MIN: u32 = 64;
pub const MEMORY_MIB_MAX: u32 = 16_384;
pub const DURATION_SECONDS_MIN: u32 = 10;
pub const DURATION_SECONDS_MAX: u32 = 86_400;
pub const MAX_LEN_MIN: u32 = 1;
pub const MAX_LEN_MAX: u32 = 16_777_216;
pub const TIMEOUT_SECONDS_MIN: u32 = 1;
pub const TIMEOUT_SECONDS_MAX: u32 = 3_600;

pub(crate) fn validate(
    raw: crate::schema::RawProjectConfig,
) -> Result<crate::schema::ProjectConfig, Vec<crate::error::ValidationError>> {
    let mut errors = Vec::new();

    validate_project(&raw.project, &mut errors);
    validate_triggers(&raw.triggers, &mut errors);

    if raw.fuzz_targets.is_empty() && raw.mutation_targets.is_empty() {
        errors.push(crate::error::ValidationError::NoTargets);
    }

    let mut seen_names = std::collections::BTreeSet::new();

    for (index, target) in raw.fuzz_targets.iter().enumerate() {
        validate_fuzz_target(index, target, &mut seen_names, &mut errors);
    }

    for (index, target) in raw.mutation_targets.iter().enumerate() {
        validate_mutation_target(index, target, &mut seen_names, &mut errors);
    }

    if !errors.is_empty() {
        return Err(errors);
    }

    Ok(crate::schema::ProjectConfig {
        project: crate::schema::ProjectMetadata {
            slug: raw.project.slug,
            repo_url: raw.project.repo_url,
            default_branch: raw.project.default_branch,
            description: raw.project.description,
        },
        triggers: crate::schema::TriggerPolicy {
            on_push: raw.triggers.on_push,
            on_pull_request: raw.triggers.on_pull_request,
            branches: raw.triggers.branches,
        },
        fuzz_targets: raw
            .fuzz_targets
            .into_iter()
            .map(|target| crate::schema::FuzzTarget {
                name: target.name,
                image: target.image,
                binary: target.binary,
                nix_flake_attr: target.nix_flake_attr,
                seed_corpus_dir: target.seed_corpus_dir,
                max_len: target.max_len,
                timeout_seconds: target.timeout_seconds,
                default_duration_seconds: target.default_duration_seconds,
                cpu_millicores: target.cpu_millicores,
                memory_mib: target.memory_mib,
                idle_eligible: target.idle_eligible,
                stop_on_crash: target.stop_on_crash,
            })
            .collect(),
        mutation_targets: raw
            .mutation_targets
            .into_iter()
            .map(|target| crate::schema::MutationTarget {
                name: target.name,
                image: target.image,
                nix_flake_attr: target.nix_flake_attr,
                tool: target.tool,
                package: target.package,
                scope: target.scope,
                default_duration_seconds: target.default_duration_seconds,
                default_overrun_policy: target.default_overrun_policy,
                cpu_millicores: target.cpu_millicores,
                memory_mib: target.memory_mib,
            })
            .collect(),
    })
}

fn validate_project(
    project: &crate::schema::RawProjectMetadata,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    if !is_valid_slug(&project.slug) {
        errors.push(crate::error::ValidationError::InvalidSlug { value: project.slug.clone() });
    }
    if !is_valid_https_url(&project.repo_url) {
        errors.push(crate::error::ValidationError::InvalidRepoUrl {
            value: project.repo_url.clone(),
        });
    }
    if !is_valid_branch(&project.default_branch) {
        errors.push(crate::error::ValidationError::InvalidDefaultBranch {
            value: project.default_branch.clone(),
        });
    }
    if let Some(description) = &project.description
        && (description.trim().is_empty()
            || description.len() > DESCRIPTION_MAX_LEN
            || description.chars().any(char::is_control))
    {
        errors.push(crate::error::ValidationError::InvalidDescription);
    }
}

fn validate_triggers(
    triggers: &crate::schema::RawTriggerPolicy,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    if triggers.branches.len() > TRIGGER_BRANCHES_MAX {
        errors.push(crate::error::ValidationError::TooManyTriggerBranches {
            count: triggers.branches.len(),
            max: TRIGGER_BRANCHES_MAX,
        });
    }
    let mut seen = std::collections::BTreeSet::new();
    for (index, branch) in triggers.branches.iter().enumerate() {
        if !is_valid_branch(branch) {
            errors.push(crate::error::ValidationError::InvalidTriggerBranch {
                path: format!("triggers.branches[{index}]"),
                value: branch.clone(),
            });
        } else if !seen.insert(branch.as_str()) {
            errors.push(crate::error::ValidationError::DuplicateTriggerBranch {
                branch: branch.clone(),
            });
        }
    }
}

fn validate_fuzz_target(
    index: usize,
    target: &crate::schema::RawFuzzTarget,
    seen_names: &mut std::collections::BTreeSet<String>,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    let prefix = format!("fuzz_targets[{index}]");
    validate_target_name(&prefix, &target.name, seen_names, errors);
    validate_image(&prefix, &target.image, errors);
    if !is_valid_container_path(&target.binary) {
        errors.push(crate::error::ValidationError::InvalidBinaryPath {
            path: format!("{prefix}.binary"),
            value: target.binary.clone(),
        });
    }
    if let Some(attr) = &target.nix_flake_attr
        && !is_valid_nix_flake_attr(attr)
    {
        errors.push(crate::error::ValidationError::InvalidNixFlakeAttr {
            path: format!("{prefix}.nix_flake_attr"),
            value: attr.clone(),
        });
    }
    if let Some(dir) = &target.seed_corpus_dir
        && !is_valid_container_path(dir)
    {
        errors.push(crate::error::ValidationError::InvalidSeedCorpusDir {
            path: format!("{prefix}.seed_corpus_dir"),
            value: dir.clone(),
        });
    }
    if let Some(max_len) = target.max_len {
        check_bounds(&format!("{prefix}.max_len"), max_len, MAX_LEN_MIN, MAX_LEN_MAX, errors);
    }
    if let Some(timeout_seconds) = target.timeout_seconds {
        check_bounds(
            &format!("{prefix}.timeout_seconds"),
            timeout_seconds,
            TIMEOUT_SECONDS_MIN,
            TIMEOUT_SECONDS_MAX,
            errors,
        );
    }
    validate_resource_bounds(
        &prefix,
        target.default_duration_seconds,
        target.cpu_millicores,
        target.memory_mib,
        errors,
    );
}

fn validate_mutation_target(
    index: usize,
    target: &crate::schema::RawMutationTarget,
    seen_names: &mut std::collections::BTreeSet<String>,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    let prefix = format!("mutation_targets[{index}]");
    validate_target_name(&prefix, &target.name, seen_names, errors);
    validate_image(&prefix, &target.image, errors);
    if let Some(attr) = &target.nix_flake_attr
        && !is_valid_nix_flake_attr(attr)
    {
        errors.push(crate::error::ValidationError::InvalidNixFlakeAttr {
            path: format!("{prefix}.nix_flake_attr"),
            value: attr.clone(),
        });
    }
    if let Some(package) = &target.package
        && !is_valid_package_name(package)
    {
        errors.push(crate::error::ValidationError::InvalidPackageName {
            path: format!("{prefix}.package"),
            value: package.clone(),
        });
    }
    if target.scope.len() > SCOPE_ARGS_MAX {
        errors.push(crate::error::ValidationError::TooManyScopeArgs {
            path: format!("{prefix}.scope"),
            count: target.scope.len(),
            max: SCOPE_ARGS_MAX,
        });
    }
    for (arg_index, arg) in target.scope.iter().enumerate() {
        if arg.is_empty() || arg.len() > SCOPE_ARG_MAX_LEN || arg.chars().any(char::is_control) {
            errors.push(crate::error::ValidationError::InvalidScopeArg {
                path: format!("{prefix}.scope[{arg_index}]"),
                value: arg.clone(),
            });
        }
    }
    validate_resource_bounds(
        &prefix,
        target.default_duration_seconds,
        target.cpu_millicores,
        target.memory_mib,
        errors,
    );
}

fn validate_target_name(
    prefix: &str,
    name: &str,
    seen_names: &mut std::collections::BTreeSet<String>,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    if !is_valid_target_name(name) {
        errors.push(crate::error::ValidationError::InvalidTargetName {
            path: format!("{prefix}.name"),
            value: name.to_owned(),
        });
        return;
    }
    if !seen_names.insert(name.to_owned()) {
        errors.push(crate::error::ValidationError::DuplicateTargetName { name: name.to_owned() });
    }
}

fn validate_image(prefix: &str, image: &str, errors: &mut Vec<crate::error::ValidationError>) {
    if !is_valid_oci_image(image) {
        errors.push(crate::error::ValidationError::InvalidImage {
            path: format!("{prefix}.image"),
            value: image.to_owned(),
        });
    }
}

fn validate_resource_bounds(
    prefix: &str,
    duration_seconds: u32,
    cpu_millicores: u32,
    memory_mib: u32,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    check_bounds(
        &format!("{prefix}.default_duration_seconds"),
        duration_seconds,
        DURATION_SECONDS_MIN,
        DURATION_SECONDS_MAX,
        errors,
    );
    check_bounds(
        &format!("{prefix}.cpu_millicores"),
        cpu_millicores,
        CPU_MILLICORES_MIN,
        CPU_MILLICORES_MAX,
        errors,
    );
    check_bounds(
        &format!("{prefix}.memory_mib"),
        memory_mib,
        MEMORY_MIB_MIN,
        MEMORY_MIB_MAX,
        errors,
    );
}

fn check_bounds(
    path: &str,
    value: u32,
    min: u32,
    max: u32,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    if value < min || value > max {
        errors.push(crate::error::ValidationError::OutOfBounds {
            path: path.to_owned(),
            value: u64::from(value),
            min: u64::from(min),
            max: u64::from(max),
        });
    }
}

fn is_valid_slug(value: &str) -> bool {
    if value.is_empty() || value.len() > SLUG_MAX_LEN {
        return false;
    }
    let bytes = value.as_bytes();
    if !is_lower_alnum(bytes[0]) || !is_lower_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    let mut previous_hyphen = false;
    for byte in bytes {
        if *byte == b'-' {
            if previous_hyphen {
                return false;
            }
            previous_hyphen = true;
        } else if is_lower_alnum(*byte) {
            previous_hyphen = false;
        } else {
            return false;
        }
    }
    true
}

fn is_valid_target_name(value: &str) -> bool {
    if value.is_empty() || value.len() > TARGET_NAME_MAX_LEN {
        return false;
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_lowercase() || !is_lower_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|byte| is_lower_alnum(*byte) || *byte == b'-' || *byte == b'_')
}

fn is_valid_https_url(value: &str) -> bool {
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    if rest.is_empty() || value.len() > REPO_URL_MAX_LEN {
        return false;
    }
    if value.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    let host = rest.split('/').next().unwrap_or("");
    if host.is_empty() || host.starts_with('.') || host.ends_with('.') || host.contains("..") {
        return false;
    }
    host.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':'))
}

fn is_valid_branch(value: &str) -> bool {
    if value.is_empty() || value.len() > BRANCH_MAX_LEN {
        return false;
    }
    if value.starts_with('/')
        || value.ends_with('/')
        || value.starts_with('.')
        || value.ends_with('.')
        || value.contains("..")
        || value.contains("//")
    {
        return false;
    }
    !value.chars().any(|ch| {
        ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    })
}

fn is_valid_oci_image(value: &str) -> bool {
    if value.is_empty() || value.len() > IMAGE_MAX_LEN {
        return false;
    }
    if value.contains("://")
        || value.contains("..")
        || value.contains("//")
        || value.chars().any(|ch| ch.is_whitespace() || ch.is_control())
    {
        return false;
    }
    let (name_and_tag, digest) = match value.split_once('@') {
        Some((left, right)) => (left, Some(right)),
        None => (value, None),
    };
    if let Some(digest_value) = digest
        && !is_valid_oci_digest(digest_value)
    {
        return false;
    }
    let last_slash = name_and_tag.rfind('/');
    let (repository, tag) = match name_and_tag.rfind(':') {
        Some(colon) if last_slash.is_none_or(|slash| colon > slash) => {
            (&name_and_tag[..colon], Some(&name_and_tag[colon + 1..]))
        },
        _ => (name_and_tag, None),
    };
    if let Some(tag_value) = tag
        && !is_valid_oci_tag(tag_value)
    {
        return false;
    }
    if repository.is_empty() || repository.starts_with('/') || repository.ends_with('/') {
        return false;
    }
    repository.split('/').all(|segment| {
        !segment.is_empty()
            && segment.bytes().all(|byte| {
                byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b':')
            })
    })
}

fn is_valid_oci_tag(value: &str) -> bool {
    if value.is_empty() || value.len() > 128 {
        return false;
    }
    let first = value.as_bytes()[0];
    if first == b'.' || first == b'-' {
        return false;
    }
    value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'.' | b'-'))
}

fn is_valid_oci_digest(value: &str) -> bool {
    let Some((algorithm, encoded)) = value.split_once(':') else {
        return false;
    };
    if algorithm.is_empty() || encoded.len() < 32 {
        return false;
    }
    algorithm.bytes().all(|byte| is_lower_alnum(byte) || matches!(byte, b'+' | b'.' | b'_' | b'-'))
        && encoded.bytes().all(|byte| byte.is_ascii_hexdigit())
}

fn is_valid_container_path(value: &str) -> bool {
    if value.len() < 2 || value.len() > CONTAINER_PATH_MAX_LEN {
        return false;
    }
    let Some(rest) = value.strip_prefix('/') else {
        return false;
    };
    if rest.ends_with('/') || value.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    rest.split('/').all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn is_valid_nix_flake_attr(value: &str) -> bool {
    if value.is_empty() || value.len() > NIX_FLAKE_ATTR_MAX_LEN {
        return false;
    }
    !value.chars().any(|ch| ch.is_whitespace() || ch.is_control())
}

fn is_valid_package_name(value: &str) -> bool {
    if value.is_empty() || value.len() > PACKAGE_NAME_MAX_LEN {
        return false;
    }
    let bytes = value.as_bytes();
    if !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_')
}

const fn is_lower_alnum(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}
