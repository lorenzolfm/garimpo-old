fn minimal_fuzz_config() -> &'static str {
    r#"
[project]
slug = "sample-proj"
repo_url = "https://github.com/lorenzolfm/sample"
default_branch = "main"

[[fuzz_targets]]
name = "parser"
image = "ghcr.io/lorenzolfm/sample-fuzz:main"
binary = "/targets/parser"
default_duration_seconds = 600
cpu_millicores = 500
memory_mib = 512
"#
}

#[test]
fn defaults_apply_when_optional_sections_and_fields_are_omitted() {
    let config = project_config::parse(minimal_fuzz_config()).unwrap();

    assert_eq!(config.project.description, None);
    assert!(!config.triggers.on_push);
    assert!(!config.triggers.on_pull_request);
    assert_eq!(config.triggers.branches, Vec::<String>::new());
    assert_eq!(config.fuzz_targets.len(), 1);
    assert_eq!(config.mutation_targets, Vec::new());

    let target = &config.fuzz_targets[0];
    assert_eq!(target.nix_flake_attr, None);
    assert_eq!(target.seed_corpus_dir, None);
    assert_eq!(target.max_len, None);
    assert_eq!(target.timeout_seconds, None);
    assert!(!target.idle_eligible);
    assert!(target.stop_on_crash);
}

#[test]
fn mutation_only_config_and_all_overrun_policies_parse_cleanly() {
    let digest = "0123456789abcdef".repeat(4);
    let input = format!(
        r#"
[project]
slug = "mut-only"
repo_url = "https://github.com/lorenzolfm/mut-only"
default_branch = "main"

[[mutation_targets]]
name = "mut_kill"
image = "ghcr.io/lorenzolfm/mut@sha256:{digest}"
tool = "cargo_mutants"
default_duration_seconds = 10
default_overrun_policy = "kill_at_end"
cpu_millicores = 100
memory_mib = 64

[[mutation_targets]]
name = "mut-allow"
image = "localhost:5000/org/mut:v1.2.3@sha256:{digest}"
tool = "cargo_mutants"
default_duration_seconds = 86400
default_overrun_policy = "allow_overrun"
cpu_millicores = 16000
memory_mib = 16384

[[mutation_targets]]
name = "mut_push"
image = "ghcr.io/lorenzolfm/mut:sha-abcdef1234"
tool = "cargo_mutants"
default_duration_seconds = 1200
default_overrun_policy = "push_next"
cpu_millicores = 2000
memory_mib = 2048
"#
    );

    let config = project_config::parse(&input).unwrap();
    assert_eq!(config.fuzz_targets, Vec::new());
    assert_eq!(config.mutation_targets.len(), 3);
    assert_eq!(
        config.mutation_targets[0].default_overrun_policy,
        project_config::OverrunPolicy::KillAtEnd,
    );
    assert_eq!(
        config.mutation_targets[1].default_overrun_policy,
        project_config::OverrunPolicy::AllowOverrun,
    );
    assert_eq!(
        config.mutation_targets[2].default_overrun_policy,
        project_config::OverrunPolicy::PushNext,
    );
}

#[test]
fn rejects_unknown_fields_in_every_table() {
    let cases = [
        format!("{}\nextra_top = true\n", minimal_fuzz_config()),
        r#"
[project]
slug = "a"
repo_url = "https://example.com/a"
default_branch = "main"
unexpected = "nope"

[[fuzz_targets]]
name = "t"
image = "ghcr.io/org/a:main"
binary = "/targets/t"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256
"#
        .to_owned(),
        format!("{}\n[triggers]\nunknown_flag = true\n", minimal_fuzz_config()),
        format!("{}\nunknown_fuzz = 1\n", minimal_fuzz_config()),
        r#"
[project]
slug = "a"
repo_url = "https://example.com/a"
default_branch = "main"

[[mutation_targets]]
name = "m"
image = "ghcr.io/org/a:main"
tool = "cargo_mutants"
default_duration_seconds = 60
default_overrun_policy = "kill_at_end"
cpu_millicores = 500
memory_mib = 256
extra = 1
"#
        .to_owned(),
    ];

    for input in cases {
        let errors = project_config::parse(&input).unwrap_err();
        assert_eq!(errors.len(), 1);
        assert!(
            matches!(&errors[0], project_config::ValidationError::Syntax { message }
                if message.contains("unknown field")),
            "unexpected error: {errors:?}",
        );
    }
}

#[test]
fn rejects_empty_target_list() {
    let input = r#"
[project]
slug = "empty"
repo_url = "https://github.com/lorenzolfm/empty"
default_branch = "main"
"#;

    let errors = project_config::parse(input).unwrap_err();
    assert_eq!(errors, vec![project_config::ValidationError::NoTargets]);
}

#[test]
fn rejects_duplicate_target_names_within_and_across_sections() {
    let input = r#"
[project]
slug = "dups"
repo_url = "https://github.com/lorenzolfm/dups"
default_branch = "main"

[[fuzz_targets]]
name = "shared"
image = "ghcr.io/org/app:main"
binary = "/targets/a"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256

[[fuzz_targets]]
name = "shared"
image = "ghcr.io/org/app:main"
binary = "/targets/b"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256

[[mutation_targets]]
name = "shared"
image = "ghcr.io/org/app:main"
tool = "cargo_mutants"
default_duration_seconds = 60
default_overrun_policy = "kill_at_end"
cpu_millicores = 500
memory_mib = 256
"#;

    let errors = project_config::parse(input).unwrap_err();
    assert_eq!(
        errors,
        vec![
            project_config::ValidationError::DuplicateTargetName { name: String::from("shared") },
            project_config::ValidationError::DuplicateTargetName { name: String::from("shared") },
        ],
    );
}

#[test]
fn rejects_duplicate_target_name_across_fuzz_and_mutation_only() {
    let input = r#"
[project]
slug = "cross"
repo_url = "https://github.com/lorenzolfm/cross"
default_branch = "main"

[[fuzz_targets]]
name = "core"
image = "ghcr.io/org/app:main"
binary = "/targets/core"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256

[[mutation_targets]]
name = "core"
image = "ghcr.io/org/app:main"
tool = "cargo_mutants"
default_duration_seconds = 60
default_overrun_policy = "push_next"
cpu_millicores = 500
memory_mib = 256
"#;

    let errors = project_config::parse(input).unwrap_err();
    assert_eq!(
        errors,
        vec![project_config::ValidationError::DuplicateTargetName { name: String::from("core") }],
    );
}

#[test]
fn rejects_out_of_bounds_resource_and_fuzzer_limits() {
    let input = r#"
[project]
slug = "bounds"
repo_url = "https://github.com/lorenzolfm/bounds"
default_branch = "main"

[[fuzz_targets]]
name = "low"
image = "ghcr.io/org/app:main"
binary = "/targets/low"
max_len = 0
timeout_seconds = 0
default_duration_seconds = 9
cpu_millicores = 99
memory_mib = 63

[[fuzz_targets]]
name = "high"
image = "ghcr.io/org/app:main"
binary = "/targets/high"
max_len = 16777217
timeout_seconds = 3601
default_duration_seconds = 86401
cpu_millicores = 16001
memory_mib = 16385

[[mutation_targets]]
name = "mut_low"
image = "ghcr.io/org/app:main"
tool = "cargo_mutants"
default_duration_seconds = 9
default_overrun_policy = "kill_at_end"
cpu_millicores = 99
memory_mib = 63

[[mutation_targets]]
name = "mut_high"
image = "ghcr.io/org/app:main"
tool = "cargo_mutants"
default_duration_seconds = 86401
default_overrun_policy = "allow_overrun"
cpu_millicores = 16001
memory_mib = 16385
"#;

    let errors = project_config::parse(input).unwrap_err();
    assert_eq!(
        errors,
        vec![
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[0].max_len"),
                value: 0,
                min: 1,
                max: 16_777_216,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[0].timeout_seconds"),
                value: 0,
                min: 1,
                max: 3_600,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[0].default_duration_seconds"),
                value: 9,
                min: 10,
                max: 86_400,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[0].cpu_millicores"),
                value: 99,
                min: 100,
                max: 16_000,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[0].memory_mib"),
                value: 63,
                min: 64,
                max: 16_384,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[1].max_len"),
                value: 16_777_217,
                min: 1,
                max: 16_777_216,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[1].timeout_seconds"),
                value: 3_601,
                min: 1,
                max: 3_600,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[1].default_duration_seconds"),
                value: 86_401,
                min: 10,
                max: 86_400,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[1].cpu_millicores"),
                value: 16_001,
                min: 100,
                max: 16_000,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("fuzz_targets[1].memory_mib"),
                value: 16_385,
                min: 64,
                max: 16_384,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("mutation_targets[0].default_duration_seconds"),
                value: 9,
                min: 10,
                max: 86_400,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("mutation_targets[0].cpu_millicores"),
                value: 99,
                min: 100,
                max: 16_000,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("mutation_targets[0].memory_mib"),
                value: 63,
                min: 64,
                max: 16_384,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("mutation_targets[1].default_duration_seconds"),
                value: 86_401,
                min: 10,
                max: 86_400,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("mutation_targets[1].cpu_millicores"),
                value: 16_001,
                min: 100,
                max: 16_000,
            },
            project_config::ValidationError::OutOfBounds {
                path: String::from("mutation_targets[1].memory_mib"),
                value: 16_385,
                min: 64,
                max: 16_384,
            },
        ],
    );
}

#[test]
fn rejects_invalid_slugs_and_accepts_max_length_slug() {
    let valid_64 = "a".repeat(project_config::SLUG_MAX_LEN);
    let ok_input = minimal_fuzz_config().replace("sample-proj", &valid_64);
    assert!(project_config::parse(&ok_input).is_ok());

    let too_long = "a".repeat(project_config::SLUG_MAX_LEN + 1);
    for bad in ["", "-lead", "trail-", "a--b", "Upper", "has_underscore", "has space", &too_long] {
        let input = minimal_fuzz_config().replace("sample-proj", bad);
        let errors = project_config::parse(&input).unwrap_err();
        assert_eq!(
            errors,
            vec![project_config::ValidationError::InvalidSlug { value: bad.to_owned() }],
            "slug {bad:?}",
        );
    }
}

#[test]
fn rejects_invalid_project_fields_and_trigger_branches() {
    let input = r#"
[project]
slug = "valid-slug"
repo_url = "http://github.com/lorenzolfm/elo"
default_branch = "main..bad"
description = "   "

[triggers]
on_push = true
branches = ["main", "main", "/bad"]

[[fuzz_targets]]
name = "BadName"
image = "https://ghcr.io/org/app:main"
binary = "relative/path"
nix_flake_attr = "has space"
seed_corpus_dir = "/corpus/../escape"
default_duration_seconds = 60
cpu_millicores = 500
memory_mib = 256

[[mutation_targets]]
name = "1invalid"
image = "ghcr.io/org/app:.badtag"
nix_flake_attr = ""
tool = "cargo_mutants"
package = "9bad"
scope = ["", "ok"]
default_duration_seconds = 60
default_overrun_policy = "kill_at_end"
cpu_millicores = 500
memory_mib = 256
"#;

    let errors = project_config::parse(input).unwrap_err();
    assert_eq!(
        errors,
        vec![
            project_config::ValidationError::InvalidRepoUrl {
                value: String::from("http://github.com/lorenzolfm/elo"),
            },
            project_config::ValidationError::InvalidDefaultBranch {
                value: String::from("main..bad"),
            },
            project_config::ValidationError::InvalidDescription,
            project_config::ValidationError::DuplicateTriggerBranch {
                branch: String::from("main"),
            },
            project_config::ValidationError::InvalidTriggerBranch {
                path: String::from("triggers.branches[2]"),
                value: String::from("/bad"),
            },
            project_config::ValidationError::InvalidTargetName {
                path: String::from("fuzz_targets[0].name"),
                value: String::from("BadName"),
            },
            project_config::ValidationError::InvalidImage {
                path: String::from("fuzz_targets[0].image"),
                value: String::from("https://ghcr.io/org/app:main"),
            },
            project_config::ValidationError::InvalidBinaryPath {
                path: String::from("fuzz_targets[0].binary"),
                value: String::from("relative/path"),
            },
            project_config::ValidationError::InvalidNixFlakeAttr {
                path: String::from("fuzz_targets[0].nix_flake_attr"),
                value: String::from("has space"),
            },
            project_config::ValidationError::InvalidSeedCorpusDir {
                path: String::from("fuzz_targets[0].seed_corpus_dir"),
                value: String::from("/corpus/../escape"),
            },
            project_config::ValidationError::InvalidTargetName {
                path: String::from("mutation_targets[0].name"),
                value: String::from("1invalid"),
            },
            project_config::ValidationError::InvalidImage {
                path: String::from("mutation_targets[0].image"),
                value: String::from("ghcr.io/org/app:.badtag"),
            },
            project_config::ValidationError::InvalidNixFlakeAttr {
                path: String::from("mutation_targets[0].nix_flake_attr"),
                value: String::new(),
            },
            project_config::ValidationError::InvalidPackageName {
                path: String::from("mutation_targets[0].package"),
                value: String::from("9bad"),
            },
            project_config::ValidationError::InvalidScopeArg {
                path: String::from("mutation_targets[0].scope[0]"),
                value: String::new(),
            },
        ],
    );

    for error in &errors {
        assert_ne!(error.to_string(), "");
    }
}

#[test]
fn rejects_too_many_trigger_branches_and_scope_args() {
    let branches: Vec<String> =
        (0..=project_config::TRIGGER_BRANCHES_MAX).map(|index| format!("\"b{index}\"")).collect();
    let scope_args: Vec<String> =
        (0..=project_config::SCOPE_ARGS_MAX).map(|index| format!("\"arg{index}\"")).collect();

    let input = format!(
        r#"
[project]
slug = "limits"
repo_url = "https://github.com/lorenzolfm/limits"
default_branch = "main"

[triggers]
branches = [{}]

[[mutation_targets]]
name = "mut"
image = "ghcr.io/org/app:main"
tool = "cargo_mutants"
scope = [{}]
default_duration_seconds = 60
default_overrun_policy = "kill_at_end"
cpu_millicores = 500
memory_mib = 256
"#,
        branches.join(", "),
        scope_args.join(", "),
    );

    let errors = project_config::parse(&input).unwrap_err();
    assert_eq!(
        errors,
        vec![
            project_config::ValidationError::TooManyTriggerBranches {
                count: project_config::TRIGGER_BRANCHES_MAX + 1,
                max: project_config::TRIGGER_BRANCHES_MAX,
            },
            project_config::ValidationError::TooManyScopeArgs {
                path: String::from("mutation_targets[0].scope"),
                count: project_config::SCOPE_ARGS_MAX + 1,
                max: project_config::SCOPE_ARGS_MAX,
            },
        ],
    );
}
