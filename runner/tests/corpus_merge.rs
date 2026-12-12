const fn nonzero(value: u32) -> std::num::NonZeroU32 {
    match std::num::NonZeroU32::new(value) {
        Some(non_zero) => non_zero,
        None => unreachable!(),
    }
}

fn sample_request() -> runner::CorpusMergeRequest {
    let run_id = uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab);
    runner::CorpusMergeRequest {
        run_id,
        project_slug: "elo".to_owned(),
        target_name: "cbor_reader".to_owned(),
        image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
        binary_path: "/usr/local/bin/cbor_reader".to_owned(),
        commit_ref: "deadbeef".to_owned(),
        cpu_millicores: runner::corpus_merge::DEFAULT_MERGE_CPU_MILLICORES,
        memory_mib: runner::corpus_merge::DEFAULT_MERGE_MEMORY_MIB,
        deadline_seconds: runner::corpus_merge::DEFAULT_MERGE_DEADLINE_SECONDS,
        data_mount_path: runner::spec::DEFAULT_DATA_MOUNT_PATH.to_owned(),
        source_corpus_path: "/data/projects/elo/corpus/cbor_reader".to_owned(),
        staging_corpus_path: format!(
            "/data/projects/elo/corpus/.merge-{}-cbor_reader",
            run_id.simple(),
        ),
        merge_control_file: None,
        budget: runner::ResourceBudget::default(),
    }
}

#[test]
fn merge_run_spec_and_k8s_manifest_preserve_all_security_invariants() {
    let request = sample_request();
    let spec = runner::build_merge_run_spec(&request).unwrap();

    assert_eq!(spec.run_id, request.run_id);
    assert_eq!(spec.project_slug, "elo");
    assert_eq!(spec.target_name, "cbor_reader");
    assert_eq!(spec.kind, runner::RunKind::Fuzz);
    assert_eq!(spec.image, "ghcr.io/lorenzolfm/elo-fuzz:main");
    assert_eq!(spec.command, vec!["/usr/local/bin/cbor_reader"]);
    assert_eq!(
        spec.args,
        vec![
            "-merge=1".to_owned(),
            request.staging_corpus_path.clone(),
            request.source_corpus_path.clone(),
        ],
    );
    assert!(spec.env.is_empty());
    assert_eq!(spec.data_mount_path, "/data");

    let config = runner::K8sRunnerConfig::default();
    let manifest = runner::build_job_manifest(&spec, &config).unwrap();

    assert_eq!(manifest["apiVersion"], "batch/v1");
    assert_eq!(manifest["kind"], "Job");
    assert_eq!(manifest["metadata"]["name"], "garimpo-0193a1b2c3d4700080000123456789ab");
    assert_eq!(manifest["metadata"]["namespace"], "default");

    let labels = &manifest["metadata"]["labels"];
    assert_eq!(labels["app"], "garimpo-job");
    assert_eq!(labels["app.kubernetes.io/managed-by"], "garimpo");
    assert_eq!(labels["garimpo.io/run-id"], request.run_id.to_string());
    assert_eq!(labels["garimpo.io/project"], "elo");
    assert_eq!(labels["garimpo.io/target"], "cbor_reader");
    assert_eq!(labels["garimpo.io/kind"], "fuzz");
    assert_eq!(manifest["metadata"]["annotations"]["garimpo.io/commit-ref"], "deadbeef");

    let job_spec = &manifest["spec"];
    assert_eq!(job_spec["backoffLimit"], 0);
    assert_eq!(job_spec["activeDeadlineSeconds"], 1_800);
    assert_eq!(job_spec["ttlSecondsAfterFinished"], 3_600);
    assert_eq!(job_spec["template"]["metadata"]["labels"], *labels);

    let pod_spec = &job_spec["template"]["spec"];
    assert_eq!(pod_spec["restartPolicy"], "Never");
    assert_eq!(pod_spec["automountServiceAccountToken"], false);
    assert_eq!(pod_spec["enableServiceLinks"], false);
    assert_eq!(pod_spec["nodeSelector"]["kubernetes.io/hostname"], "homelab-2");

    let pod_security = &pod_spec["securityContext"];
    assert_eq!(pod_security["runAsNonRoot"], true);
    assert_eq!(pod_security["runAsUser"], 65_532);
    assert_eq!(pod_security["runAsGroup"], 65_532);
    assert_eq!(pod_security["seccompProfile"]["type"], "RuntimeDefault");

    let containers = pod_spec["containers"].as_array().unwrap();
    assert_eq!(containers.len(), 1);
    let container = &containers[0];
    assert_eq!(container["name"], "runner");
    assert_eq!(container["image"], "ghcr.io/lorenzolfm/elo-fuzz:main");
    assert_eq!(container["imagePullPolicy"], "Always");
    assert_eq!(container["command"], serde_json::json!(["/usr/local/bin/cbor_reader"]));
    assert_eq!(
        container["args"],
        serde_json::json!(["-merge=1", request.staging_corpus_path, request.source_corpus_path,]),
    );

    let container_security = &container["securityContext"];
    assert_eq!(container_security["runAsNonRoot"], true);
    assert_eq!(container_security["runAsUser"], 65_532);
    assert_eq!(container_security["runAsGroup"], 65_532);
    assert_eq!(container_security["allowPrivilegeEscalation"], false);
    assert_eq!(container_security["readOnlyRootFilesystem"], true);
    assert_eq!(container_security["capabilities"]["drop"], serde_json::json!(["ALL"]));
    assert_eq!(container_security["seccompProfile"]["type"], "RuntimeDefault");

    let resources = &container["resources"];
    assert_eq!(resources["requests"]["cpu"], "2000m");
    assert_eq!(resources["limits"]["cpu"], "2000m");
    assert_eq!(resources["requests"]["memory"], "3072Mi");
    assert_eq!(resources["limits"]["memory"], "3072Mi");

    let mounts = container["volumeMounts"].as_array().unwrap();
    assert_eq!(mounts.len(), 2);
    assert_eq!(mounts[0]["name"], "data");
    assert_eq!(mounts[0]["mountPath"], "/data");
    assert_eq!(mounts[1]["name"], "tmp");
    assert_eq!(mounts[1]["mountPath"], "/tmp");

    let volumes = pod_spec["volumes"].as_array().unwrap();
    assert_eq!(volumes.len(), 2);
    assert_eq!(volumes[0]["name"], "data");
    assert_eq!(volumes[0]["persistentVolumeClaim"]["claimName"], "garimpo-data");
    assert_eq!(volumes[1]["name"], "tmp");
    assert_eq!(volumes[1]["emptyDir"]["medium"], "Memory");
    assert_eq!(volumes[1]["emptyDir"]["sizeLimit"], "256Mi");
}

#[test]
fn merge_run_spec_includes_control_file_flag_when_configured() {
    let mut request = sample_request();
    let control = format!("{}.control", request.staging_corpus_path);
    request.merge_control_file = Some(control.clone());

    let spec = runner::build_merge_run_spec(&request).unwrap();
    assert_eq!(
        spec.args,
        vec![
            "-merge=1".to_owned(),
            format!("-merge_control_file={control}"),
            request.staging_corpus_path.clone(),
            request.source_corpus_path.clone(),
        ],
    );

    let config = runner::K8sRunnerConfig::default();
    let manifest = runner::build_job_manifest(&spec, &config).unwrap();
    let container = &manifest["spec"]["template"]["spec"]["containers"][0];
    assert_eq!(
        container["args"],
        serde_json::json!([
            "-merge=1",
            format!("-merge_control_file={control}"),
            request.staging_corpus_path,
            request.source_corpus_path,
        ]),
    );

    let mut hyphenated = sample_request();
    hyphenated.staging_corpus_path =
        format!("/data/projects/elo/corpus/.merge-{}-cbor_reader", hyphenated.run_id.hyphenated());
    hyphenated.merge_control_file = Some(format!("{}.control", hyphenated.staging_corpus_path));
    let hyphenated_spec = runner::build_merge_run_spec(&hyphenated).unwrap();
    assert_eq!(
        hyphenated_spec.args,
        vec![
            "-merge=1".to_owned(),
            format!("-merge_control_file={}.control", hyphenated.staging_corpus_path),
            hyphenated.staging_corpus_path,
            hyphenated.source_corpus_path,
        ],
    );

    let mut nix_binary = sample_request();
    nix_binary.binary_path = "/nix/store/abc123-elo-fuzz+1.0/bin/cbor_reader".to_owned();
    assert!(runner::build_merge_run_spec(&nix_binary).is_ok());
}

#[test]
fn rejects_invalid_binary_paths_and_writable_mount_executables() {
    let bad_binaries = [
        "",
        "cbor_reader",
        "./cbor_reader",
        "/",
        "/usr/local/bin/cbor_reader/",
        "/usr//bin/cbor_reader",
        "/usr/local/bin/../sbin/cbor_reader",
        "/usr/./bin/cbor_reader",
        "/usr/local/bin/cbor reader",
        "/usr/local/bin/cbor\0reader",
        "/usr/local/bin/cbor\nreader",
        "/usr/local/bin\\cbor_reader",
        "/usr/local/bin/cbor;id",
        "/usr/local/bin/cbor|cat",
        "/usr/local/bin/cbor&id",
        "/usr/local/bin/$(id)",
        "/usr/local/bin/`id`",
        "/usr/local/bin/cbor'quote",
        "/usr/local/bin/cbor\"quote",
        "/usr/local/bin/cbor*glob",
        "/tmp",
        "/tmp/cbor_reader",
        "/data",
        "/data/cbor_reader",
        "/data/projects/elo/corpus/cbor_reader",
    ];

    for bad in bad_binaries {
        let mut request = sample_request();
        request.binary_path = bad.to_owned();
        assert!(
            matches!(
                runner::build_merge_run_spec(&request),
                Err(runner::RunnerError::InvalidSpec { field: "binary_path", .. }),
            ),
            "expected binary_path {bad:?} to be rejected",
        );
    }

    let mut exact_max = sample_request();
    exact_max.binary_path = format!(
        "/{}/{}/{}/{}",
        "a".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX),
        "b".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX),
        "c".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX),
        "d".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX),
    );
    assert_eq!(exact_max.binary_path.len(), runner::corpus_merge::BINARY_PATH_BYTES_MAX);
    assert!(runner::build_merge_run_spec(&exact_max).is_ok());

    let mut overlong_segment = sample_request();
    overlong_segment.binary_path =
        format!("/{}", "a".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX + 1));
    assert!(matches!(
        runner::build_merge_run_spec(&overlong_segment),
        Err(runner::RunnerError::InvalidSpec { field: "binary_path", .. }),
    ));

    let mut too_long = sample_request();
    too_long.binary_path = format!(
        "/{}/{}/{}/{}/{}",
        "a".repeat(250),
        "b".repeat(250),
        "c".repeat(250),
        "d".repeat(250),
        "e".repeat(30),
    );
    assert!(too_long.binary_path.len() > runner::corpus_merge::BINARY_PATH_BYTES_MAX);
    assert!(matches!(
        runner::build_merge_run_spec(&too_long),
        Err(runner::RunnerError::InvalidSpec { field: "binary_path", .. }),
    ));
}

#[test]
fn rejects_unsafe_source_staging_and_control_paths() {
    let bad_sources = [
        "",
        "projects/elo/corpus/cbor_reader",
        "/data",
        "/data/projects/elo/corpus",
        "/data/projects/elo/corpus/cbor_reader/",
        "/data/projects/elo/corpus/other_target",
        "/data/projects/other/corpus/cbor_reader",
        "/data/projects/elo/crashes/cbor_reader",
        "/data-evil/projects/elo/corpus/cbor_reader",
        "/tmp/projects/elo/corpus/cbor_reader",
        "/data/projects/elo/corpus/../corpus/cbor_reader",
    ];
    for bad in bad_sources {
        let mut request = sample_request();
        request.source_corpus_path = bad.to_owned();
        assert!(
            matches!(
                runner::build_merge_run_spec(&request),
                Err(runner::RunnerError::InvalidSpec { field: "source_corpus_path", .. }),
            ),
            "expected source_corpus_path {bad:?} to be rejected",
        );
    }

    let base = sample_request();
    let other_run = uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_9999_9999_9999);
    let bad_stagings = [
        String::new(),
        "/data".to_owned(),
        "/data/projects/elo/corpus".to_owned(),
        "/data/projects/elo/corpus/cbor_reader".to_owned(),
        "/data/projects/elo/corpus/cbor_reader/.merge-1".to_owned(),
        "/data/projects/elo/corpus/other_live_target".to_owned(),
        "/data/projects/elo/corpus/.merge-".to_owned(),
        "/data/projects/elo/corpus/.merge-has space".to_owned(),
        "/data/projects/elo/corpus/.merge-bad/nested".to_owned(),
        "/data/projects/elo/crashes/.merge-1".to_owned(),
        "/data/projects/other/corpus/.merge-1".to_owned(),
        "/tmp/.merge-1".to_owned(),
        "/data/projects/elo/corpus/.merge-1/".to_owned(),
        "/data/projects/elo/corpus/../corpus/.merge-1".to_owned(),
        format!("/data/projects/elo/corpus/.merge-{}-cbor_reader", other_run.simple()),
        format!("/data/projects/elo/corpus/.merge-{}-other_target", base.run_id.simple()),
    ];
    for bad in bad_stagings {
        let mut request = sample_request();
        request.staging_corpus_path = bad.clone();
        assert!(
            matches!(
                runner::build_merge_run_spec(&request),
                Err(runner::RunnerError::InvalidSpec { field: "staging_corpus_path", .. }),
            ),
            "expected staging_corpus_path {bad:?} to be rejected",
        );
    }

    let bad_controls = [
        String::new(),
        base.source_corpus_path.clone(),
        base.staging_corpus_path.clone(),
        format!("{}/control", base.staging_corpus_path),
        format!("{}/control", base.source_corpus_path),
        "/data/projects/elo/corpus/live_file".to_owned(),
        "/data/projects/elo/corpus/.merge-".to_owned(),
        "/data/projects/other/corpus/.merge-1.control".to_owned(),
        "/tmp/.merge-1.control".to_owned(),
        format!("/data/projects/elo/corpus/.merge-{}-cbor_reader.control", other_run.simple()),
        format!("/data/projects/elo/corpus/.merge-{}-other_target.control", base.run_id.simple()),
        format!("{}.other", base.staging_corpus_path),
    ];
    for bad in bad_controls {
        let mut request = sample_request();
        request.merge_control_file = Some(bad.clone());
        assert!(
            matches!(
                runner::build_merge_run_spec(&request),
                Err(runner::RunnerError::InvalidSpec { field: "merge_control_file", .. }),
            ),
            "expected merge_control_file {bad:?} to be rejected",
        );
    }

    for bad_mount in ["/data;id", "/data$(id)", "/data\\evil"] {
        let mut request = sample_request();
        request.data_mount_path = bad_mount.to_owned();
        request.source_corpus_path = format!("{bad_mount}/projects/elo/corpus/cbor_reader");
        request.staging_corpus_path =
            format!("{bad_mount}/projects/elo/corpus/.merge-{}-cbor_reader", base.run_id.simple());
        assert!(
            matches!(
                runner::build_merge_run_spec(&request),
                Err(runner::RunnerError::InvalidSpec { field: "data_mount_path", .. }),
            ),
            "expected data_mount_path {bad_mount:?} to be rejected",
        );
    }

    let simple_prefix_len =
        runner::corpus_merge::STAGING_DIR_PREFIX.len() + base.run_id.simple().to_string().len() + 1;
    let max_staging_target =
        "t".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX - simple_prefix_len);
    let mut exact_staging = sample_request();
    exact_staging.target_name = max_staging_target.clone();
    exact_staging.source_corpus_path = format!("/data/projects/elo/corpus/{max_staging_target}");
    exact_staging.staging_corpus_path = format!(
        "/data/projects/elo/corpus/.merge-{}-{max_staging_target}",
        exact_staging.run_id.simple(),
    );
    assert!(runner::build_merge_run_spec(&exact_staging).is_ok());

    exact_staging.merge_control_file =
        Some(format!("{}.control", exact_staging.staging_corpus_path));
    assert!(matches!(
        runner::build_merge_run_spec(&exact_staging),
        Err(runner::RunnerError::InvalidSpec { field: "merge_control_file", .. }),
    ));

    let overlong_staging_target =
        "t".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX - simple_prefix_len + 1);
    let mut overlong_staging = sample_request();
    overlong_staging.target_name = overlong_staging_target.clone();
    overlong_staging.source_corpus_path =
        format!("/data/projects/elo/corpus/{overlong_staging_target}");
    overlong_staging.staging_corpus_path = format!(
        "/data/projects/elo/corpus/.merge-{}-{overlong_staging_target}",
        overlong_staging.run_id.simple(),
    );
    assert!(matches!(
        runner::build_merge_run_spec(&overlong_staging),
        Err(runner::RunnerError::InvalidSpec { field: "staging_corpus_path", .. }),
    ));
}

#[test]
fn rejects_invalid_slugs_images_and_over_budget_resources() {
    for bad in ["", ".", "..", ".hidden", "-dash", "a/b", "has space", "bad\0slug"] {
        let mut bad_proj = sample_request();
        bad_proj.project_slug = bad.to_owned();
        assert!(
            matches!(
                runner::build_merge_run_spec(&bad_proj),
                Err(runner::RunnerError::InvalidSpec { field: "project_slug", .. }),
            ),
            "project_slug {bad:?}",
        );

        let mut bad_target = sample_request();
        bad_target.target_name = bad.to_owned();
        assert!(
            matches!(
                runner::build_merge_run_spec(&bad_target),
                Err(runner::RunnerError::InvalidSpec { field: "target_name", .. }),
            ),
            "target_name {bad:?}",
        );
    }

    let max_slug = "p".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX);
    let mut exact_slug = sample_request();
    exact_slug.project_slug = max_slug.clone();
    exact_slug.source_corpus_path = format!("/data/projects/{max_slug}/corpus/cbor_reader");
    exact_slug.staging_corpus_path = format!(
        "/data/projects/{max_slug}/corpus/.merge-{}-cbor_reader",
        exact_slug.run_id.simple(),
    );
    assert!(runner::build_merge_run_spec(&exact_slug).is_ok());

    let mut overlong_slug = sample_request();
    overlong_slug.project_slug = "p".repeat(runner::corpus_merge::MERGE_SEGMENT_BYTES_MAX + 1);
    assert!(matches!(
        runner::build_merge_run_spec(&overlong_slug),
        Err(runner::RunnerError::InvalidSpec { field: "project_slug", .. }),
    ));

    for bad_image in ["", "   ", "-flag-image", "ghcr.io/bad image:latest", "img\nnewline"] {
        let mut request = sample_request();
        request.image = bad_image.to_owned();
        assert!(
            matches!(
                runner::build_merge_run_spec(&request),
                Err(runner::RunnerError::InvalidSpec { field: "image", .. }),
            ),
            "image {bad_image:?}",
        );
    }

    let mut at_ceiling = sample_request();
    at_ceiling.cpu_millicores = at_ceiling.budget.max_cpu_millicores;
    at_ceiling.memory_mib = at_ceiling.budget.max_memory_mib;
    at_ceiling.deadline_seconds = at_ceiling.budget.max_deadline_seconds;
    assert!(runner::build_merge_run_spec(&at_ceiling).is_ok());

    let mut over_cpu = sample_request();
    over_cpu.cpu_millicores = nonzero(over_cpu.budget.max_cpu_millicores.get() + 1);
    assert!(matches!(
        runner::build_merge_run_spec(&over_cpu),
        Err(runner::RunnerError::InvalidSpec { field: "cpu_millicores", .. }),
    ));

    let mut over_mem = sample_request();
    over_mem.memory_mib = nonzero(over_mem.budget.max_memory_mib.get() + 1);
    assert!(matches!(
        runner::build_merge_run_spec(&over_mem),
        Err(runner::RunnerError::InvalidSpec { field: "memory_mib", .. }),
    ));

    let mut over_deadline = sample_request();
    over_deadline.deadline_seconds = nonzero(over_deadline.budget.max_deadline_seconds.get() + 1);
    assert!(matches!(
        runner::build_merge_run_spec(&over_deadline),
        Err(runner::RunnerError::InvalidSpec { field: "deadline_seconds", .. }),
    ));

    let mut request_value = serde_json::to_value(sample_request()).unwrap();
    request_value["unknown_field"] = serde_json::json!(true);
    assert!(serde_json::from_value::<runner::CorpusMergeRequest>(request_value).is_err());
}
