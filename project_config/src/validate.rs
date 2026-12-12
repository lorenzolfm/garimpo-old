pub const CONFIG_BYTES_MAX: usize = 262_144;
pub const TARGETS_MAX: usize = 128;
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

const DNS_LABEL_MAX_LEN: usize = 63;
const OCI_TAG_MAX_LEN: usize = 128;
const OCI_DIGEST_HEX_MIN_LEN: usize = 32;
const SHA256_HEX_LEN: usize = 64;
const SHA512_HEX_LEN: usize = 128;

const _: () = assert!(CONFIG_BYTES_MAX > 0);
const _: () = assert!(TARGETS_MAX > 0);
const _: () = assert!(SLUG_MAX_LEN > 0);
const _: () = assert!(TARGET_NAME_MAX_LEN > 0);
const _: () = assert!(PACKAGE_NAME_MAX_LEN > 0);
const _: () = assert!(DESCRIPTION_MAX_LEN > 0);
const _: () = assert!(BRANCH_MAX_LEN > 0);
const _: () = assert!(REPO_URL_MAX_LEN > "https://".len());
const _: () = assert!(IMAGE_MAX_LEN > 0);
const _: () = assert!(CONTAINER_PATH_MAX_LEN >= 2);
const _: () = assert!(NIX_FLAKE_ATTR_MAX_LEN > 0);
const _: () = assert!(SCOPE_ARG_MAX_LEN > 0);
const _: () = assert!(SCOPE_ARGS_MAX > 0);
const _: () = assert!(TRIGGER_BRANCHES_MAX > 0);
const _: () = assert!(CPU_MILLICORES_MIN > 0);
const _: () = assert!(CPU_MILLICORES_MIN <= CPU_MILLICORES_MAX);
const _: () = assert!(MEMORY_MIB_MIN > 0);
const _: () = assert!(MEMORY_MIB_MIN <= MEMORY_MIB_MAX);
const _: () = assert!(DURATION_SECONDS_MIN > 0);
const _: () = assert!(DURATION_SECONDS_MIN <= DURATION_SECONDS_MAX);
const _: () = assert!(MAX_LEN_MIN > 0);
const _: () = assert!(MAX_LEN_MIN <= MAX_LEN_MAX);
const _: () = assert!(TIMEOUT_SECONDS_MIN > 0);
const _: () = assert!(TIMEOUT_SECONDS_MIN <= TIMEOUT_SECONDS_MAX);
const _: () = assert!(OCI_DIGEST_HEX_MIN_LEN <= SHA256_HEX_LEN);
const _: () = assert!(SHA256_HEX_LEN < SHA512_HEX_LEN);

pub(crate) fn validate(
    raw: crate::schema::RawProjectConfig,
) -> Result<crate::schema::ProjectConfig, crate::error::ParseError> {
    let mut errors = Vec::new();

    validate_project(&raw.project, &mut errors);
    validate_triggers(&raw.triggers, &mut errors);

    let total_targets = raw.fuzz_targets.len().saturating_add(raw.mutation_targets.len());
    if total_targets == 0 {
        errors.push(crate::error::ValidationError::NoTargets);
    } else if total_targets > TARGETS_MAX {
        errors.push(crate::error::ValidationError::TooManyTargets {
            count: total_targets,
            max: TARGETS_MAX,
        });
    }

    let mut seen_names = std::collections::BTreeSet::new();

    for (index, target) in raw.fuzz_targets.iter().enumerate().take(TARGETS_MAX) {
        validate_fuzz_target(index, target, &mut seen_names, &mut errors);
    }

    for (index, target) in raw.mutation_targets.iter().enumerate().take(TARGETS_MAX) {
        validate_mutation_target(index, target, &mut seen_names, &mut errors);
    }

    if !errors.is_empty() {
        return Err(crate::error::ParseError::new(errors));
    }

    assert_eq!(errors.len(), 0);
    assert!(total_targets >= 1);
    assert!(total_targets <= TARGETS_MAX);
    assert_eq!(seen_names.len(), total_targets);
    assert!(raw.triggers.branches.len() <= TRIGGER_BRANCHES_MAX);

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
        && (description.len() > DESCRIPTION_MAX_LEN
            || description.trim().is_empty()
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
    for (index, branch) in triggers.branches.iter().enumerate().take(TRIGGER_BRANCHES_MAX) {
        assert!(index < TRIGGER_BRANCHES_MAX);
        if !is_valid_branch(branch) {
            errors.push(crate::error::ValidationError::InvalidTriggerBranch {
                path: format!("triggers.branches[{index}]"),
                value: branch.clone(),
            });
        } else if !seen.insert(branch.as_str()) {
            errors.push(crate::error::ValidationError::DuplicateTriggerBranch {
                path: format!("triggers.branches[{index}]"),
                branch: branch.clone(),
            });
        }
    }
    assert!(seen.len() <= TRIGGER_BRANCHES_MAX);
}

fn validate_fuzz_target(
    index: usize,
    target: &crate::schema::RawFuzzTarget,
    seen_names: &mut std::collections::BTreeSet<String>,
    errors: &mut Vec<crate::error::ValidationError>,
) {
    assert!(index < TARGETS_MAX);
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
    assert!(index < TARGETS_MAX);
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
    for (arg_index, arg) in target.scope.iter().enumerate().take(SCOPE_ARGS_MAX) {
        assert!(arg_index < SCOPE_ARGS_MAX);
        if arg.len() > SCOPE_ARG_MAX_LEN
            || arg.trim().is_empty()
            || arg.chars().any(char::is_control)
        {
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
    assert_ne!(prefix, "");
    let path = format!("{prefix}.name");
    if !is_valid_target_name(name) {
        errors.push(crate::error::ValidationError::InvalidTargetName {
            path,
            value: name.to_owned(),
        });
        return;
    }
    if !seen_names.insert(name.to_owned()) {
        errors.push(crate::error::ValidationError::DuplicateTargetName {
            path,
            name: name.to_owned(),
        });
    }
}

fn validate_image(prefix: &str, image: &str, errors: &mut Vec<crate::error::ValidationError>) {
    assert_ne!(prefix, "");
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
    assert_ne!(prefix, "");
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
    assert_ne!(path, "");
    assert!(min <= max);
    if value < min || value > max {
        errors.push(crate::error::ValidationError::OutOfBounds {
            path: path.to_owned(),
            value,
            min,
            max,
        });
    }
}

fn is_valid_slug(value: &str) -> bool {
    if value.is_empty() || value.len() > SLUG_MAX_LEN {
        return false;
    }
    let bytes = value.as_bytes();
    assert_ne!(bytes, b"");
    assert!(bytes.len() <= SLUG_MAX_LEN);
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
    assert_ne!(bytes, b"");
    assert!(bytes.len() <= TARGET_NAME_MAX_LEN);
    if !bytes[0].is_ascii_lowercase() || !is_lower_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|byte| is_lower_alnum(*byte) || *byte == b'-' || *byte == b'_')
}

fn is_valid_https_url(value: &str) -> bool {
    if value.len() > REPO_URL_MAX_LEN {
        return false;
    }
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let (authority, path) = match rest.split_once('/') {
        Some((left, right)) => (left, Some(right)),
        None => (rest, None),
    };
    if !is_valid_authority(authority) {
        return false;
    }
    let Some(path_value) = path else {
        return true;
    };
    is_valid_url_path(path_value)
}

fn is_valid_authority(authority: &str) -> bool {
    let (host, port) = match authority.split_once(':') {
        Some((left, right)) => (left, Some(right)),
        None => (authority, None),
    };
    if let Some(port_value) = port
        && !is_valid_port(port_value)
    {
        return false;
    }
    host.split('.').all(is_valid_host_label)
}

pub(crate) fn is_valid_host_label(label: &str) -> bool {
    if label.is_empty() || label.len() > DNS_LABEL_MAX_LEN {
        return false;
    }
    let bytes = label.as_bytes();
    assert_ne!(bytes, b"");
    assert!(bytes.len() <= DNS_LABEL_MAX_LEN);
    if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

pub(crate) fn is_valid_port(port: &str) -> bool {
    if port.starts_with('0') || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    port.parse::<u16>().is_ok()
}

pub(crate) fn is_valid_url_path(path: &str) -> bool {
    assert!(path.len() < REPO_URL_MAX_LEN);
    path.split('/').all(|segment| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment.bytes().all(is_valid_url_path_byte)
    })
}

const fn is_valid_url_path_byte(byte: u8) -> bool {
    byte.is_ascii_graphic()
        && !matches!(byte, b'?' | b'#' | b'"' | b'\'' | b'<' | b'>' | b'`' | b'\\')
}

pub(crate) fn is_valid_branch(value: &str) -> bool {
    if value.len() > BRANCH_MAX_LEN {
        return false;
    }
    if value.starts_with('-') || value == "@" || value.contains("..") || value.contains("@{") {
        return false;
    }
    if value.chars().any(|ch| {
        ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return false;
    }
    value.split('/').all(|segment| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && !segment.ends_with('.')
            && segment.strip_suffix(".lock").is_none()
    })
}

fn is_valid_oci_image(value: &str) -> bool {
    if value.len() > IMAGE_MAX_LEN || value.contains("..") {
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
    let (repository_prefix, final_segment, tag) = match name_and_tag.rsplit_once('/') {
        Some((prefix, last)) => match last.split_once(':') {
            Some((name_part, tag_value)) => (Some(prefix), name_part, Some(tag_value)),
            None => (Some(prefix), last, None),
        },
        None => match name_and_tag.split_once(':') {
            Some((name_part, tag_value)) => (None, name_part, Some(tag_value)),
            None => (None, name_and_tag, None),
        },
    };
    if tag.is_none() && digest.is_none() {
        return false;
    }
    if let Some(tag_value) = tag
        && !is_valid_oci_tag(tag_value)
    {
        return false;
    }
    is_valid_oci_repository(repository_prefix, final_segment)
}

fn is_valid_oci_repository(prefix: Option<&str>, final_segment: &str) -> bool {
    if !is_valid_oci_path_segment(final_segment) {
        return false;
    }
    let Some(prefix_value) = prefix else {
        return true;
    };
    let (first, rest) = match prefix_value.split_once('/') {
        Some((left, right)) => (left, Some(right)),
        None => (prefix_value, None),
    };
    let first_ok = if first.contains('.') || first.contains(':') {
        is_valid_authority(first)
    } else {
        is_valid_oci_path_segment(first)
    };
    first_ok && rest.is_none_or(|segments| segments.split('/').all(is_valid_oci_path_segment))
}

fn is_valid_oci_path_segment(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    let bytes = segment.as_bytes();
    assert_ne!(bytes, b"");
    if !is_lower_alnum(bytes[0]) || !is_lower_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    bytes.iter().all(|byte| is_lower_alnum(*byte) || matches!(*byte, b'.' | b'-' | b'_'))
}

fn is_valid_oci_tag(value: &str) -> bool {
    if value.is_empty() || value.len() > OCI_TAG_MAX_LEN {
        return false;
    }
    let bytes = value.as_bytes();
    assert_ne!(bytes, b"");
    assert!(bytes.len() <= OCI_TAG_MAX_LEN);
    if bytes[0] == b'.' || bytes[0] == b'-' {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'.' | b'-'))
}

fn is_valid_oci_digest(value: &str) -> bool {
    let Some((algorithm, encoded)) = value.split_once(':') else {
        return false;
    };
    if !is_valid_oci_digest_algorithm(algorithm) {
        return false;
    }
    let valid_len = match algorithm {
        "sha256" => encoded.len() == SHA256_HEX_LEN,
        "sha512" => encoded.len() == SHA512_HEX_LEN,
        _ => encoded.len() >= OCI_DIGEST_HEX_MIN_LEN,
    };
    valid_len && encoded.bytes().all(is_lower_hex)
}

fn is_valid_oci_digest_algorithm(algorithm: &str) -> bool {
    if algorithm.is_empty() {
        return false;
    }
    let bytes = algorithm.as_bytes();
    assert_ne!(bytes, b"");
    if !is_lower_alnum(bytes[0]) || !is_lower_alnum(bytes[bytes.len() - 1]) {
        return false;
    }
    let mut previous_separator = false;
    for byte in bytes {
        if is_lower_alnum(*byte) {
            previous_separator = false;
        } else if matches!(*byte, b'+' | b'.' | b'_' | b'-') {
            if previous_separator {
                return false;
            }
            previous_separator = true;
        } else {
            return false;
        }
    }
    true
}

fn is_valid_container_path(value: &str) -> bool {
    if value.len() > CONTAINER_PATH_MAX_LEN {
        return false;
    }
    let Some(rest) = value.strip_prefix('/') else {
        return false;
    };
    if value.chars().any(|ch| ch.is_whitespace() || ch.is_control()) {
        return false;
    }
    rest.split('/').all(|segment| !segment.is_empty() && segment != "." && segment != "..")
}

fn is_valid_nix_flake_attr(value: &str) -> bool {
    if value.len() > NIX_FLAKE_ATTR_MAX_LEN {
        return false;
    }
    value.split('.').all(is_valid_nix_attr_segment)
}

fn is_valid_nix_attr_segment(segment: &str) -> bool {
    if segment.is_empty() {
        return false;
    }
    let bytes = segment.as_bytes();
    assert_ne!(bytes, b"");
    if !bytes[0].is_ascii_alphanumeric() && bytes[0] != b'_' {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || matches!(*byte, b'_' | b'-'))
}

fn is_valid_package_name(value: &str) -> bool {
    if value.is_empty() || value.len() > PACKAGE_NAME_MAX_LEN {
        return false;
    }
    let bytes = value.as_bytes();
    assert_ne!(bytes, b"");
    assert!(bytes.len() <= PACKAGE_NAME_MAX_LEN);
    if !bytes[0].is_ascii_alphabetic() {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-' || *byte == b'_')
}

const fn is_lower_alnum(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

pub(crate) const fn is_lower_hex(byte: u8) -> bool {
    byte.is_ascii_digit() || matches!(byte, b'a'..=b'f')
}
