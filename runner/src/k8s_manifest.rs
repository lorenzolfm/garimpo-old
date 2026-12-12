pub const RUNNER_CONTAINER_NAME: &str = "runner";
pub const DEFAULT_NODE_NAME: &str = "homelab-2";
pub const DEFAULT_PVC_NAME: &str = "garimpo-data";
pub const DEFAULT_NAMESPACE: &str = "default";
pub const DEFAULT_RUN_AS_USER: std::num::NonZeroU32 = crate::spec::nonzero_u32(65_532);
pub const DEFAULT_RUN_AS_GROUP: std::num::NonZeroU32 = crate::spec::nonzero_u32(65_532);
pub const DEFAULT_TTL_SECONDS_AFTER_FINISHED: u32 = 3_600;
pub const TTL_SECONDS_AFTER_FINISHED_MAX: u32 = 2_147_483_647;
pub const DEFAULT_TMP_SIZE_LIMIT_MIB: std::num::NonZeroU32 = crate::spec::nonzero_u32(256);

pub const APP_LABEL: &str = "app";
pub const APP_JOB_VALUE: &str = "garimpo-job";
pub const MANAGED_BY_LABEL: &str = "app.kubernetes.io/managed-by";
pub const MANAGED_BY_VALUE: &str = "garimpo";
pub const RUN_ID_LABEL: &str = "garimpo.io/run-id";
pub const PROJECT_LABEL: &str = "garimpo.io/project";
pub const TARGET_LABEL: &str = "garimpo.io/target";
pub const KIND_LABEL: &str = "garimpo.io/kind";
pub const COMMIT_REF_ANNOTATION: &str = "garimpo.io/commit-ref";

const LABEL_VALUE_MAX_LEN: usize = 63;

const _: () = assert!(DEFAULT_TTL_SECONDS_AFTER_FINISHED <= TTL_SECONDS_AFTER_FINISHED_MAX);
const _: () = assert!(TTL_SECONDS_AFTER_FINISHED_MAX <= i32::MAX.cast_unsigned());
const _: () = assert!(LABEL_VALUE_MAX_LEN == 63);

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub enum ImagePullPolicy {
    #[default]
    Always,
    IfNotPresent,
    Never,
}

impl ImagePullPolicy {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Always => "Always",
            Self::IfNotPresent => "IfNotPresent",
            Self::Never => "Never",
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq, serde::Deserialize, serde::Serialize)]
pub struct K8sRunnerConfig {
    pub namespace: String,
    pub node_name: String,
    pub pvc_name: String,
    pub run_as_user: std::num::NonZeroU32,
    pub run_as_group: std::num::NonZeroU32,
    pub ttl_seconds_after_finished: u32,
    pub tmp_size_limit_mib: std::num::NonZeroU32,
    pub image_pull_policy: ImagePullPolicy,
    pub budget: crate::spec::ResourceBudget,
}

impl Default for K8sRunnerConfig {
    fn default() -> Self {
        Self {
            namespace: DEFAULT_NAMESPACE.to_owned(),
            node_name: DEFAULT_NODE_NAME.to_owned(),
            pvc_name: DEFAULT_PVC_NAME.to_owned(),
            run_as_user: DEFAULT_RUN_AS_USER,
            run_as_group: DEFAULT_RUN_AS_GROUP,
            ttl_seconds_after_finished: DEFAULT_TTL_SECONDS_AFTER_FINISHED,
            tmp_size_limit_mib: DEFAULT_TMP_SIZE_LIMIT_MIB,
            image_pull_policy: ImagePullPolicy::Always,
            budget: crate::spec::ResourceBudget::default(),
        }
    }
}

impl K8sRunnerConfig {
    pub fn validate(&self) -> Result<(), crate::error::RunnerError> {
        if let Err(reason) = crate::spec::validate_dns_label(&self.namespace) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "namespace",
                reason: reason.to_owned(),
            });
        }
        if let Err(reason) = crate::spec::validate_dns_subdomain(&self.node_name) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "node_name",
                reason: reason.to_owned(),
            });
        }
        if let Err(reason) = crate::spec::validate_dns_label(&self.pvc_name) {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "pvc_name",
                reason: reason.to_owned(),
            });
        }
        if self.ttl_seconds_after_finished > TTL_SECONDS_AFTER_FINISHED_MAX {
            return Err(crate::error::RunnerError::InvalidConfig {
                field: "ttl_seconds_after_finished",
                reason: format!(
                    "must be at most {TTL_SECONDS_AFTER_FINISHED_MAX} (Kubernetes int32 max)"
                ),
            });
        }
        Ok(())
    }
}

#[must_use]
pub fn sanitize_label_value(raw: &str) -> String {
    let mut cleaned = String::with_capacity(raw.len().min(LABEL_VALUE_MAX_LEN));
    for ch in raw.chars() {
        if cleaned.len() >= LABEL_VALUE_MAX_LEN {
            break;
        }
        if ch.is_ascii_alphanumeric() || ch == '-' || ch == '_' || ch == '.' {
            cleaned.push(ch);
        } else {
            cleaned.push('-');
        }
    }
    let trimmed = cleaned.trim_matches(|ch: char| !ch.is_ascii_alphanumeric());
    let sanitized = if trimmed.is_empty() { "unknown".to_owned() } else { trimmed.to_owned() };
    assert_ne!(sanitized, "");
    assert!(sanitized.len() <= LABEL_VALUE_MAX_LEN);
    assert!(sanitized.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric));
    assert!(sanitized.as_bytes().last().is_some_and(u8::is_ascii_alphanumeric));
    sanitized
}

pub fn build_job_manifest(
    spec: &crate::spec::RunSpec,
    config: &K8sRunnerConfig,
) -> Result<serde_json::Value, crate::error::RunnerError> {
    config.validate()?;
    spec.validate_for_k8s(&config.budget)?;

    let handle = crate::spec::JobHandle::for_run(spec.run_id);
    let uid = config.run_as_user.get();
    let gid = config.run_as_group.get();
    let tmp_limit = config.tmp_size_limit_mib.get();
    let cpu = format!("{}m", spec.cpu_millicores.get());
    let memory = format!("{}Mi", spec.memory_mib.get());
    let data_mount = spec.data_mount_path.as_str();
    let ttl_seconds = i32::try_from(config.ttl_seconds_after_finished).unwrap_or(i32::MAX);

    assert!(uid > 0);
    assert!(gid > 0);
    assert!(tmp_limit > 0);
    assert_ne!(data_mount, "/");
    assert_ne!(data_mount, "/tmp");

    let labels = serde_json::json!({
        APP_LABEL: APP_JOB_VALUE,
        MANAGED_BY_LABEL: MANAGED_BY_VALUE,
        RUN_ID_LABEL: spec.run_id.to_string(),
        PROJECT_LABEL: sanitize_label_value(&spec.project_slug),
        TARGET_LABEL: sanitize_label_value(&spec.target_name),
        KIND_LABEL: spec.kind.as_str(),
    });

    let mut env_map = std::collections::BTreeMap::new();
    for (key, value) in &spec.env {
        assert!(!crate::spec::is_reserved_env_key(key));
        let previous = env_map.insert(key.clone(), value.clone());
        assert!(previous.is_none());
    }
    for (key, value) in [
        ("GARIMPO_RUN_ID", spec.run_id.to_string()),
        ("GARIMPO_PROJECT", spec.project_slug.clone()),
        ("GARIMPO_TARGET", spec.target_name.clone()),
        ("GARIMPO_KIND", spec.kind.as_str().to_owned()),
        ("GARIMPO_COMMIT_REF", spec.commit_ref.clone()),
        ("GARIMPO_DATA_DIR", data_mount.to_owned()),
        ("TMPDIR", "/tmp".to_owned()),
    ] {
        let previous = env_map.insert(key.to_owned(), value);
        assert!(previous.is_none());
    }
    let env_entries: Vec<serde_json::Value> = env_map
        .into_iter()
        .map(|(name, value)| serde_json::json!({ "name": name, "value": value }))
        .collect();

    let mut container = serde_json::Map::new();
    container.insert("name".to_owned(), serde_json::json!(RUNNER_CONTAINER_NAME));
    container.insert("image".to_owned(), serde_json::json!(spec.image));
    container
        .insert("imagePullPolicy".to_owned(), serde_json::json!(config.image_pull_policy.as_str()));
    if !spec.command.is_empty() {
        container.insert("command".to_owned(), serde_json::json!(spec.command));
    }
    if !spec.args.is_empty() {
        container.insert("args".to_owned(), serde_json::json!(spec.args));
    }
    container.insert("env".to_owned(), serde_json::Value::Array(env_entries));
    container.insert(
        "securityContext".to_owned(),
        serde_json::json!({
            "runAsNonRoot": true,
            "runAsUser": uid,
            "runAsGroup": gid,
            "allowPrivilegeEscalation": false,
            "readOnlyRootFilesystem": true,
            "capabilities": {
                "drop": ["ALL"],
            },
            "seccompProfile": {
                "type": "RuntimeDefault",
            },
        }),
    );
    container.insert(
        "resources".to_owned(),
        serde_json::json!({
            "requests": {
                "cpu": cpu,
                "memory": memory,
            },
            "limits": {
                "cpu": cpu,
                "memory": memory,
            },
        }),
    );
    container.insert(
        "volumeMounts".to_owned(),
        serde_json::json!([
            {
                "name": "data",
                "mountPath": data_mount,
            },
            {
                "name": "tmp",
                "mountPath": "/tmp",
            },
        ]),
    );

    Ok(serde_json::json!({
        "apiVersion": "batch/v1",
        "kind": "Job",
        "metadata": {
            "name": handle.as_str(),
            "namespace": config.namespace,
            "labels": labels,
            "annotations": {
                COMMIT_REF_ANNOTATION: spec.commit_ref,
                "ignore-check.kube-linter.io/no-readiness-probe":
                    "batch Job: no serving surface",
                "ignore-check.kube-linter.io/no-liveness-probe":
                    "batch Job: a probe restart would abandon a run",
            },
        },
        "spec": {
            "backoffLimit": 0,
            "activeDeadlineSeconds": i64::from(spec.deadline_seconds.get()),
            "ttlSecondsAfterFinished": ttl_seconds,
            "template": {
                "metadata": {
                    "labels": labels,
                },
                "spec": {
                    "restartPolicy": "Never",
                    "automountServiceAccountToken": false,
                    "enableServiceLinks": false,
                    "nodeSelector": {
                        "kubernetes.io/hostname": config.node_name,
                    },
                    "securityContext": {
                        "runAsNonRoot": true,
                        "runAsUser": uid,
                        "runAsGroup": gid,
                        "seccompProfile": {
                            "type": "RuntimeDefault",
                        },
                    },
                    "containers": [serde_json::Value::Object(container)],
                    "volumes": [
                        {
                            "name": "data",
                            "persistentVolumeClaim": {
                                "claimName": config.pvc_name,
                            },
                        },
                        {
                            "name": "tmp",
                            "emptyDir": {
                                "medium": "Memory",
                                "sizeLimit": format!("{tmp_limit}Mi"),
                            },
                        },
                    ],
                },
            },
        },
    }))
}

#[cfg(test)]
mod tests {
    fn sample_spec() -> crate::spec::RunSpec {
        let mut env = std::collections::BTreeMap::new();
        env.insert("RUST_BACKTRACE".to_owned(), "1".to_owned());
        crate::spec::RunSpec {
            run_id: uuid::Uuid::from_u128(0x0193_a1b2_c3d4_7000_8000_0123_4567_89ab),
            project_slug: "elo".to_owned(),
            target_name: "cbor_reader".to_owned(),
            kind: crate::spec::RunKind::Fuzz,
            image: "ghcr.io/lorenzolfm/elo-fuzz:main".to_owned(),
            command: vec!["/usr/local/bin/fuzz".to_owned()],
            args: vec!["--max-total-time=3600".to_owned()],
            env,
            commit_ref: "deadbeef".to_owned(),
            cpu_millicores: std::num::NonZeroU32::new(2_000).unwrap(),
            memory_mib: std::num::NonZeroU32::new(3_072).unwrap(),
            deadline_seconds: std::num::NonZeroU32::new(14_400).unwrap(),
            data_mount_path: "/data".to_owned(),
        }
    }

    #[test]
    fn manifest_enforces_every_hardened_security_and_schema_invariant() {
        let spec = sample_spec();
        let config = crate::k8s_manifest::K8sRunnerConfig::default();

        let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();

        assert_eq!(manifest["apiVersion"], "batch/v1");
        assert_eq!(manifest["kind"], "Job");
        assert_eq!(manifest["metadata"]["name"], "garimpo-0193a1b2c3d4700080000123456789ab");
        assert_eq!(manifest["metadata"]["namespace"], "default");

        let labels = &manifest["metadata"]["labels"];
        assert_eq!(labels["app"], "garimpo-job");
        assert_eq!(labels["app.kubernetes.io/managed-by"], "garimpo");
        assert_eq!(labels["garimpo.io/run-id"], spec.run_id.to_string());
        assert_eq!(labels["garimpo.io/project"], "elo");
        assert_eq!(labels["garimpo.io/target"], "cbor_reader");
        assert_eq!(labels["garimpo.io/kind"], "fuzz");
        assert_eq!(manifest["metadata"]["annotations"]["garimpo.io/commit-ref"], "deadbeef");

        let job_spec = &manifest["spec"];
        assert_eq!(job_spec["backoffLimit"], 0);
        assert_eq!(job_spec["activeDeadlineSeconds"], 14_400);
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
        assert_eq!(container["command"], serde_json::json!(["/usr/local/bin/fuzz"]));
        assert_eq!(container["args"], serde_json::json!(["--max-total-time=3600"]));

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
        assert_eq!(resources["requests"]["memory"], resources["limits"]["memory"]);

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
    fn config_deserialization_rejects_root_uid_gid_and_zero_tmp_limit() {
        let base = serde_json::to_value(crate::k8s_manifest::K8sRunnerConfig::default()).unwrap();
        for field in ["run_as_user", "run_as_group", "tmp_size_limit_mib"] {
            let mut value = base.clone();
            value[field] = serde_json::json!(0);
            assert!(
                serde_json::from_value::<crate::k8s_manifest::K8sRunnerConfig>(value).is_err(),
                "expected zero {field} to fail deserialization",
            );
        }
    }

    #[test]
    fn manifest_omits_command_and_args_when_empty() {
        let mut spec = sample_spec();
        spec.command.clear();
        spec.args.clear();
        let config = crate::k8s_manifest::K8sRunnerConfig::default();
        let manifest = crate::k8s_manifest::build_job_manifest(&spec, &config).unwrap();
        let container = manifest["spec"]["template"]["spec"]["containers"][0].as_object().unwrap();
        assert!(!container.contains_key("command"));
        assert!(!container.contains_key("args"));
    }

    #[test]
    fn sanitize_label_value_produces_valid_kubernetes_labels() {
        assert_eq!(crate::k8s_manifest::sanitize_label_value("elo"), "elo");
        assert_eq!(crate::k8s_manifest::sanitize_label_value("foo/bar:baz"), "foo-bar-baz");
        assert_eq!(crate::k8s_manifest::sanitize_label_value("---"), "unknown");
        let long = format!("{}-end", "a".repeat(80));
        let sanitized = crate::k8s_manifest::sanitize_label_value(&long);
        assert!(sanitized.len() <= 63);
        assert!(sanitized.chars().next().unwrap().is_ascii_alphanumeric());
        assert!(sanitized.chars().last().unwrap().is_ascii_alphanumeric());
    }

    #[test]
    fn config_and_spec_validation_reject_unsafe_inputs() {
        let config = crate::k8s_manifest::K8sRunnerConfig::default();
        let budget = config.budget;

        let mut bad_image = sample_spec();
        bad_image.image = "ghcr.io/bad image".to_owned();
        assert!(crate::k8s_manifest::build_job_manifest(&bad_image, &config).is_err());

        let mut over_mem = sample_spec();
        over_mem.memory_mib = std::num::NonZeroU32::new(budget.max_memory_mib.get() + 1).unwrap();
        assert!(crate::k8s_manifest::build_job_manifest(&over_mem, &config).is_err());

        for bad_path in ["/", "/tmp", "/tmp/nested", "/data/../etc"] {
            let mut bad_mount = sample_spec();
            bad_mount.data_mount_path = bad_path.to_owned();
            assert!(
                crate::k8s_manifest::build_job_manifest(&bad_mount, &config).is_err(),
                "{bad_path}",
            );
        }

        for reserved in ["GARIMPO_RUN_ID", "GARIMPO_DATA_DIR", "TMPDIR", "HOME"] {
            let mut bad_env = sample_spec();
            bad_env.env.insert(reserved.to_owned(), "override".to_owned());
            assert!(
                crate::k8s_manifest::build_job_manifest(&bad_env, &config).is_err(),
                "{reserved}",
            );
        }

        let bad_ns = crate::k8s_manifest::K8sRunnerConfig {
            namespace: "Bad_Namespace".to_owned(),
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(bad_ns.validate().is_err());

        let max_ttl = crate::k8s_manifest::K8sRunnerConfig {
            ttl_seconds_after_finished: crate::k8s_manifest::TTL_SECONDS_AFTER_FINISHED_MAX,
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(max_ttl.validate().is_ok());

        let bad_ttl = crate::k8s_manifest::K8sRunnerConfig {
            ttl_seconds_after_finished: crate::k8s_manifest::TTL_SECONDS_AFTER_FINISHED_MAX + 1,
            ..crate::k8s_manifest::K8sRunnerConfig::default()
        };
        assert!(bad_ttl.validate().is_err());
    }
}
