pub const DEFAULT_MERGE_CPU_MILLICORES: std::num::NonZeroU32 = crate::spec::nonzero_u32(2_000);
pub const DEFAULT_MERGE_MEMORY_MIB: std::num::NonZeroU32 = crate::spec::nonzero_u32(3_072);
pub const DEFAULT_MERGE_DEADLINE_SECONDS: std::num::NonZeroU32 = crate::spec::nonzero_u32(1_800);

pub const MERGE_PATH_BYTES_MAX: usize = 4_096;
pub const MERGE_SEGMENT_BYTES_MAX: usize = 255;
pub const BINARY_PATH_BYTES_MAX: usize = 1_024;
pub const STAGING_DIR_PREFIX: &str = ".merge-";
pub const MERGE_CONTROL_SUFFIX: &str = ".control";
pub const MERGE_FLAG: &str = "-merge=1";
pub const MERGE_CONTROL_FILE_FLAG_PREFIX: &str = "-merge_control_file=";

const _: () =
    assert!(DEFAULT_MERGE_CPU_MILLICORES.get() <= crate::spec::DEFAULT_MAX_CPU_MILLICORES.get());
const _: () = assert!(DEFAULT_MERGE_MEMORY_MIB.get() <= crate::spec::DEFAULT_MAX_MEMORY_MIB.get());
const _: () = assert!(
    DEFAULT_MERGE_DEADLINE_SECONDS.get() <= crate::spec::DEFAULT_MAX_DEADLINE_SECONDS.get()
);
const _: () = assert!(MERGE_SEGMENT_BYTES_MAX <= MERGE_PATH_BYTES_MAX);
const _: () = assert!(BINARY_PATH_BYTES_MAX <= MERGE_PATH_BYTES_MAX);
const _: () =
    assert!(STAGING_DIR_PREFIX.len() + MERGE_CONTROL_SUFFIX.len() < MERGE_SEGMENT_BYTES_MAX);

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
#[serde(deny_unknown_fields)]
pub struct CorpusMergeRequest {
    pub run_id: uuid::Uuid,
    pub project_slug: String,
    pub target_name: String,
    pub image: String,
    pub binary_path: String,
    pub commit_ref: String,
    pub cpu_millicores: std::num::NonZeroU32,
    pub memory_mib: std::num::NonZeroU32,
    pub deadline_seconds: std::num::NonZeroU32,
    pub data_mount_path: String,
    pub source_corpus_path: String,
    pub staging_corpus_path: String,
    pub merge_control_file: Option<String>,
    pub budget: crate::spec::ResourceBudget,
}

pub fn build_merge_run_spec(
    request: &CorpusMergeRequest,
) -> Result<crate::spec::RunSpec, crate::error::RunnerError> {
    validate_slug_component("project_slug", &request.project_slug)?;
    validate_slug_component("target_name", &request.target_name)?;
    crate::spec::validate_data_mount_path(&request.data_mount_path)?;
    validate_normalized_abs_path(
        "data_mount_path",
        &request.data_mount_path,
        crate::spec::DATA_MOUNT_PATH_BYTES_MAX,
    )?;

    if request.image.starts_with('-') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "image",
            reason: "container image reference must not start with '-'".to_owned(),
        });
    }

    validate_binary_path(&request.binary_path, &request.data_mount_path)?;

    let corpus_root =
        format!("{}/projects/{}/corpus", request.data_mount_path, request.project_slug);
    let expected_source = format!("{corpus_root}/{}", request.target_name);
    let expected_staging_simple = format!(
        "{corpus_root}/{STAGING_DIR_PREFIX}{}-{}",
        request.run_id.simple(),
        request.target_name,
    );
    let expected_staging_hyphenated = format!(
        "{corpus_root}/{STAGING_DIR_PREFIX}{}-{}",
        request.run_id.hyphenated(),
        request.target_name,
    );

    validate_corpus_path(
        "source_corpus_path",
        &request.source_corpus_path,
        &request.data_mount_path,
    )?;
    if request.source_corpus_path != expected_source {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "source_corpus_path",
            reason: format!("must equal project target corpus path '{expected_source}'"),
        });
    }

    validate_corpus_path(
        "staging_corpus_path",
        &request.staging_corpus_path,
        &request.data_mount_path,
    )?;
    if request.staging_corpus_path != expected_staging_simple
        && request.staging_corpus_path != expected_staging_hyphenated
    {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "staging_corpus_path",
            reason: format!(
                "must equal canonical run staging path '{expected_staging_simple}' or \
                 '{expected_staging_hyphenated}'"
            ),
        });
    }

    assert!(!is_same_or_inside(&request.staging_corpus_path, &request.source_corpus_path));
    assert!(!is_same_or_inside(&request.source_corpus_path, &request.staging_corpus_path));

    if let Some(control_path) = &request.merge_control_file {
        validate_corpus_path("merge_control_file", control_path, &request.data_mount_path)?;
        let expected_control = format!("{}{MERGE_CONTROL_SUFFIX}", request.staging_corpus_path);
        if *control_path != expected_control {
            return Err(crate::error::RunnerError::InvalidSpec {
                field: "merge_control_file",
                reason: format!("must equal staging control path '{expected_control}'"),
            });
        }
        assert!(!is_same_or_inside(control_path, &request.source_corpus_path));
        assert!(!is_same_or_inside(&request.source_corpus_path, control_path));
        assert!(!is_same_or_inside(control_path, &request.staging_corpus_path));
        assert!(!is_same_or_inside(&request.staging_corpus_path, control_path));
    }

    let mut args = Vec::with_capacity(4);
    args.push(MERGE_FLAG.to_owned());
    if let Some(control_path) = &request.merge_control_file {
        args.push(format!("{MERGE_CONTROL_FILE_FLAG_PREFIX}{control_path}"));
    }
    args.push(request.staging_corpus_path.clone());
    args.push(request.source_corpus_path.clone());

    let spec = crate::spec::RunSpec {
        run_id: request.run_id,
        project_slug: request.project_slug.clone(),
        target_name: request.target_name.clone(),
        kind: crate::spec::RunKind::Fuzz,
        image: request.image.clone(),
        command: vec![request.binary_path.clone()],
        args,
        env: std::collections::BTreeMap::new(),
        commit_ref: request.commit_ref.clone(),
        cpu_millicores: request.cpu_millicores,
        memory_mib: request.memory_mib,
        deadline_seconds: request.deadline_seconds,
        data_mount_path: request.data_mount_path.clone(),
    };

    spec.validate_for_k8s(&request.budget)?;

    let expected_args_len = if request.merge_control_file.is_some() { 4 } else { 3 };
    assert_eq!(spec.command.len(), 1);
    assert_eq!(spec.args.len(), expected_args_len);
    assert_eq!(spec.args.first().map(String::as_str), Some(MERGE_FLAG));
    assert_eq!(
        spec.args.get(expected_args_len - 2).map(String::as_str),
        Some(request.staging_corpus_path.as_str()),
    );
    assert_eq!(spec.args.last().map(String::as_str), Some(request.source_corpus_path.as_str()));
    assert_ne!(request.source_corpus_path, request.staging_corpus_path);
    Ok(spec)
}

fn validate_slug_component(
    field: &'static str,
    value: &str,
) -> Result<(), crate::error::RunnerError> {
    assert_ne!(field, "");
    if value.is_empty() {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not be empty".to_owned(),
        });
    }
    if value.len() > MERGE_SEGMENT_BYTES_MAX {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: format!("must be at most {MERGE_SEGMENT_BYTES_MAX} bytes"),
        });
    }
    if value.starts_with('.') || value.starts_with('-') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not be a traversal segment or start with '.' or '-'".to_owned(),
        });
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must contain only ASCII alphanumeric characters, '-', '_', or '.'".to_owned(),
        });
    }
    assert_ne!(value, "");
    assert!(value.len() <= MERGE_SEGMENT_BYTES_MAX);
    Ok(())
}

fn validate_normalized_abs_path(
    field: &'static str,
    path: &str,
    max_len: usize,
) -> Result<(), crate::error::RunnerError> {
    assert_ne!(field, "");
    assert!(max_len >= 2);
    assert!(max_len <= MERGE_PATH_BYTES_MAX);
    if !path.starts_with('/') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must be an absolute path starting with '/'".to_owned(),
        });
    }
    if path == "/" {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not be root '/'".to_owned(),
        });
    }
    if path.ends_with('/') {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: "must not end with '/'".to_owned(),
        });
    }
    if path.len() > max_len {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: format!("must be at most {max_len} bytes"),
        });
    }
    let Some(remainder) = path.strip_prefix('/') else {
        unreachable!("validated leading '/'");
    };
    for segment in remainder.split('/') {
        if segment.is_empty() || segment == "." || segment == ".." {
            return Err(crate::error::RunnerError::InvalidSpec {
                field,
                reason: "must be a normalized absolute path without '.', '..', or empty segments"
                    .to_owned(),
            });
        }
        if segment.len() > MERGE_SEGMENT_BYTES_MAX {
            return Err(crate::error::RunnerError::InvalidSpec {
                field,
                reason: format!("path segment exceeds {MERGE_SEGMENT_BYTES_MAX} bytes"),
            });
        }
        if !segment
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'+'))
        {
            return Err(crate::error::RunnerError::InvalidSpec {
                field,
                reason: "path segments must contain only ASCII alphanumeric characters, '-', '_', \
                         '.', or '+'"
                    .to_owned(),
            });
        }
    }
    assert!(path.starts_with('/'));
    assert!(!path.ends_with('/'));
    assert!(path.len() <= max_len);
    Ok(())
}

fn validate_binary_path(
    binary_path: &str,
    data_mount_path: &str,
) -> Result<(), crate::error::RunnerError> {
    validate_normalized_abs_path("binary_path", binary_path, BINARY_PATH_BYTES_MAX)?;
    if is_same_or_inside(binary_path, "/tmp") {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "binary_path",
            reason: "must not execute a binary from writable '/tmp'".to_owned(),
        });
    }
    if is_same_or_inside(binary_path, data_mount_path) {
        return Err(crate::error::RunnerError::InvalidSpec {
            field: "binary_path",
            reason: "must not execute a binary from writable data mount".to_owned(),
        });
    }
    assert!(!is_same_or_inside(binary_path, "/tmp"));
    assert!(!is_same_or_inside(binary_path, data_mount_path));
    Ok(())
}

fn validate_corpus_path(
    field: &'static str,
    path: &str,
    data_mount_path: &str,
) -> Result<(), crate::error::RunnerError> {
    assert_ne!(field, "");
    validate_normalized_abs_path(field, path, MERGE_PATH_BYTES_MAX)?;
    if !is_strictly_inside(path, data_mount_path) {
        return Err(crate::error::RunnerError::InvalidSpec {
            field,
            reason: format!("must be strictly inside data mount '{data_mount_path}'"),
        });
    }
    assert!(is_strictly_inside(path, data_mount_path));
    Ok(())
}

fn is_same_or_inside(path: &str, prefix: &str) -> bool {
    path == prefix || is_strictly_inside(path, prefix)
}

fn is_strictly_inside(path: &str, prefix: &str) -> bool {
    assert!(prefix.starts_with('/'));
    assert_ne!(prefix, "/");
    assert!(!prefix.ends_with('/'));
    path.strip_prefix(prefix).is_some_and(|rest| rest.starts_with('/'))
}
