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

fn minimal_mutation_config() -> &'static str {
    r#"
[project]
slug = "sample-proj"
repo_url = "https://github.com/lorenzolfm/sample"
default_branch = "main"

[[mutation_targets]]
name = "mut"
image = "ghcr.io/lorenzolfm/sample-mut:main"
tool = "cargo_mutants"
default_duration_seconds = 600
default_overrun_policy = "kill_at_end"
cpu_millicores = 500
memory_mib = 512
"#
}

#[test]
fn defaults_apply_when_optional_sections_and_fields_are_omitted() {
    let config = project_config::parse(minimal_fuzz_config()).unwrap();

    assert_eq!(config.project().description(), None);
    assert!(!config.triggers().on_push());
    assert!(!config.triggers().on_pull_request());
    assert_eq!(config.triggers().branches(), Vec::<String>::new());
    assert_eq!(config.fuzz_targets().len(), 1);
    assert_eq!(config.mutation_targets(), []);

    let target = &config.fuzz_targets()[0];
    assert_eq!(target.nix_flake_attr(), None);
    assert_eq!(target.seed_corpus_dir(), None);
    assert_eq!(target.max_len(), None);
    assert_eq!(target.timeout_seconds(), None);
    assert!(!target.idle_eligible());
    assert!(target.stop_on_crash());
}

#[test]
fn trigger_flags_and_stop_on_crash_false_round_trip() {
    let input = format!(
        "{}\nstop_on_crash = false\n[triggers]\non_push = true\non_pull_request = true\n",
        minimal_fuzz_config(),
    );
    let config = project_config::parse(&input).unwrap();

    assert!(config.triggers().on_push());
    assert!(config.triggers().on_pull_request());
    assert!(!config.fuzz_targets()[0].stop_on_crash());
}

#[test]
fn mutation_only_config_and_all_overrun_policies_parse_cleanly() {
    let sha256 = "0123456789abcdef".repeat(4);
    let sha512 = "0123456789abcdef".repeat(8);
    let blake3 = "0123456789abcdef".repeat(2);
    let input = format!(
        r#"
[project]
slug = "mut-only"
repo_url = "https://github.com/lorenzolfm/mut-only"
default_branch = "main"

[[mutation_targets]]
name = "mut_kill"
image = "ghcr.io/lorenzolfm/mut@sha256:{sha256}"
nix_flake_attr = "packages.x86_64-linux.elo-mutants"
tool = "cargo_mutants"
default_duration_seconds = 10
default_overrun_policy = "kill_at_end"
cpu_millicores = 100
memory_mib = 64

[[mutation_targets]]
name = "mut-allow"
image = "localhost:5000/org/mut:v1.2.3@sha512:{sha512}"
tool = "cargo_mutants"
default_duration_seconds = 86400
default_overrun_policy = "allow_overrun"
cpu_millicores = 16000
memory_mib = 16384

[[mutation_targets]]
name = "mut_push"
image = "org/mut:sha-abcdef1234@blake3+v1:{blake3}"
tool = "cargo_mutants"
default_duration_seconds = 1200
default_overrun_policy = "push_next"
cpu_millicores = 2000
memory_mib = 2048
"#
    );

    let config = project_config::parse(&input).unwrap();
    assert_eq!(config.fuzz_targets(), []);
    assert_eq!(config.mutation_targets().len(), 3);
    assert_eq!(
        config.mutation_targets()[0].nix_flake_attr(),
        Some("packages.x86_64-linux.elo-mutants"),
    );
    assert_eq!(
        config.mutation_targets()[0].default_overrun_policy(),
        project_config::OverrunPolicy::KillAtEnd,
    );
    assert_eq!(
        config.mutation_targets()[1].default_overrun_policy(),
        project_config::OverrunPolicy::AllowOverrun,
    );
    assert_eq!(
        config.mutation_targets()[2].default_overrun_policy(),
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
        format!("{}\nextra = 1\n", minimal_mutation_config()),
    ];

    for input in cases {
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(error.len(), 1);
        assert!(
            matches!(&error[0], project_config::ValidationError::Syntax { message }
                if message.contains("unknown field")),
            "unexpected error: {error:?}",
        );
    }
}

#[test]
fn rejects_config_exceeding_byte_limit_and_accepts_exact_limit() {
    let base = minimal_fuzz_config();
    let exact_padding = project_config::CONFIG_BYTES_MAX - base.len();
    let exact_input = format!("{base}{}", "\n".repeat(exact_padding));
    assert_eq!(exact_input.len(), project_config::CONFIG_BYTES_MAX);
    assert!(project_config::parse(&exact_input).is_ok());

    let too_large = format!("{exact_input}\n");
    let error = project_config::parse(&too_large).unwrap_err();
    assert_eq!(
        error.into_vec(),
        vec![project_config::ValidationError::ConfigTooLarge {
            bytes: project_config::CONFIG_BYTES_MAX + 1,
            max: project_config::CONFIG_BYTES_MAX,
        }],
    );
}

#[test]
fn rejects_empty_target_list_and_too_many_targets() {
    let empty_input = r#"
[project]
slug = "empty"
repo_url = "https://github.com/lorenzolfm/empty"
default_branch = "main"
"#;

    let error = project_config::parse(empty_input).unwrap_err();
    assert_eq!(error.as_ref(), [project_config::ValidationError::NoTargets]);

    let mut parts = vec![String::from(
        "[project]\nslug = \"many\"\nrepo_url = \"https://github.com/org/many\"\n\
         default_branch = \"main\"\n",
    )];
    for index in 0..project_config::TARGETS_MAX {
        parts.push(format!(
            "\n[[fuzz_targets]]\nname = \"t{index}\"\nimage = \"ghcr.io/org/app:main\"\n\
             binary = \"/t/{index}\"\ndefault_duration_seconds = 60\n\
             cpu_millicores = 500\nmemory_mib = 256\n",
        ));
    }
    let exact = parts.join("");
    assert_eq!(
        project_config::parse(&exact).unwrap().fuzz_targets().len(),
        project_config::TARGETS_MAX,
    );

    parts.push(String::from(
        "\n[[mutation_targets]]\nname = \"overflow\"\nimage = \"ghcr.io/org/app:main\"\n\
         tool = \"cargo_mutants\"\ndefault_duration_seconds = 60\n\
         default_overrun_policy = \"kill_at_end\"\ncpu_millicores = 500\nmemory_mib = 256\n",
    ));
    let too_many = parts.join("");
    let error = project_config::parse(&too_many).unwrap_err();
    assert_eq!(
        error.into_vec(),
        vec![project_config::ValidationError::TooManyTargets {
            count: project_config::TARGETS_MAX + 1,
            max: project_config::TARGETS_MAX,
        }],
    );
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

    let error = project_config::parse(input).unwrap_err();
    assert_eq!(
        error.into_vec(),
        vec![
            project_config::ValidationError::DuplicateTargetName {
                path: String::from("fuzz_targets[1].name"),
                name: String::from("shared"),
            },
            project_config::ValidationError::DuplicateTargetName {
                path: String::from("mutation_targets[0].name"),
                name: String::from("shared"),
            },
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

    let error = project_config::parse(input).unwrap_err();
    assert_eq!(
        error.into_vec(),
        vec![project_config::ValidationError::DuplicateTargetName {
            path: String::from("mutation_targets[0].name"),
            name: String::from("core"),
        }],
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

    let error = project_config::parse(input).unwrap_err();
    assert_eq!(
        error.into_vec(),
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
fn accepts_exact_min_and_max_fuzzer_limits() {
    let min_input = format!(
        "{}\nmax_len = {}\ntimeout_seconds = {}\n",
        minimal_fuzz_config(),
        project_config::MAX_LEN_MIN,
        project_config::TIMEOUT_SECONDS_MIN,
    );
    let min_cfg = project_config::parse(&min_input).unwrap();
    assert_eq!(min_cfg.fuzz_targets()[0].max_len(), Some(project_config::MAX_LEN_MIN));
    assert_eq!(
        min_cfg.fuzz_targets()[0].timeout_seconds(),
        Some(project_config::TIMEOUT_SECONDS_MIN),
    );

    let max_input = format!(
        "{}\nmax_len = {}\ntimeout_seconds = {}\n",
        minimal_fuzz_config(),
        project_config::MAX_LEN_MAX,
        project_config::TIMEOUT_SECONDS_MAX,
    );
    let max_cfg = project_config::parse(&max_input).unwrap();
    assert_eq!(max_cfg.fuzz_targets()[0].max_len(), Some(project_config::MAX_LEN_MAX));
    assert_eq!(
        max_cfg.fuzz_targets()[0].timeout_seconds(),
        Some(project_config::TIMEOUT_SECONDS_MAX),
    );
}

#[test]
fn validates_slug_and_description_boundaries() {
    let valid_64 = "a".repeat(project_config::SLUG_MAX_LEN);
    let ok_input = minimal_fuzz_config().replace("sample-proj", &valid_64);
    assert!(project_config::parse(&ok_input).is_ok());

    let too_long = "a".repeat(project_config::SLUG_MAX_LEN + 1);
    for bad in ["", "-lead", "trail-", "a--b", "Upper", "has_underscore", "has space", &too_long] {
        let input = minimal_fuzz_config().replace("sample-proj", bad);
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidSlug { value: bad.to_owned() }],
            "slug {bad:?}",
        );
    }

    let exact_desc = "x".repeat(project_config::DESCRIPTION_MAX_LEN);
    let ok_desc = minimal_fuzz_config().replace(
        "default_branch = \"main\"",
        &format!("default_branch = \"main\"\ndescription = \"{exact_desc}\""),
    );
    assert_eq!(
        project_config::parse(&ok_desc).unwrap().project().description(),
        Some(exact_desc.as_str())
    );

    let over_desc = "x".repeat(project_config::DESCRIPTION_MAX_LEN + 1);
    for bad in ["", "   ", "bad\\u0007bell", &over_desc] {
        let input = minimal_fuzz_config().replace(
            "default_branch = \"main\"",
            &format!("default_branch = \"main\"\ndescription = \"{bad}\""),
        );
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidDescription],
            "description {bad:?}",
        );
    }
}

#[test]
fn validates_https_repo_urls_strictly() {
    let max_label = "a".repeat(63);
    let max_url_path = "a".repeat(project_config::REPO_URL_MAX_LEN - "https://example.com/".len());
    for good in [
        "https://github.com",
        "https://github.com/lorenzolfm/elo",
        "https://github.com/lorenzolfm/elo.git",
        "https://git.internal:8443/org/repo",
        "https://git-host.example.com:65535/a/b",
        &format!("https://{max_label}.com/a"),
        &format!("https://example.com/{max_url_path}"),
    ] {
        let input = minimal_fuzz_config().replace("https://github.com/lorenzolfm/sample", good);
        assert!(project_config::parse(&input).is_ok(), "expected valid repo_url {good:?}");
    }

    let over_label = "a".repeat(64);
    let over_url_path =
        "a".repeat(project_config::REPO_URL_MAX_LEN - "https://example.com/".len() + 1);
    for bad in [
        "http://github.com/org/repo",
        "https://",
        "https://:",
        "https://github.com:",
        "https://github.com:0/org/repo",
        "https://github.com:080/org/repo",
        "https://github.com:+80/org/repo",
        "https://github.com:65536/org/repo",
        "https://github.com:abc/org/repo",
        "https://github.com:80:90/org/repo",
        "https://.github.com/org/repo",
        "https://github.com./org/repo",
        "https://a..b.com/org/repo",
        "https://-bad.com/org/repo",
        "https://bad-.com/org/repo",
        "https://bad_host.com/org/repo",
        "https://user:pass@github.com/org/repo",
        "https://github.com/",
        "https://github.com/org//repo",
        "https://github.com/org/./repo",
        "https://github.com/org/../repo",
        "https://github.com/org/repo?token=1",
        "https://github.com/org/repo#frag",
        "https://github.com/org/repo space",
        "https://github.com/org/repo'quote",
        "https://github.com/org/repo<tag>",
        "https://github.com/org/repo`tick`",
        &format!("https://{over_label}.com/a"),
        &format!("https://example.com/{over_url_path}"),
    ] {
        let input = minimal_fuzz_config().replace("https://github.com/lorenzolfm/sample", bad);
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidRepoUrl { value: bad.to_owned() }],
            "expected invalid repo_url {bad:?}",
        );
    }
}

#[test]
fn validates_branch_names_against_git_ref_rules() {
    let max_branch = "a".repeat(project_config::BRANCH_MAX_LEN);
    for good in ["main", "release/v1.2", "feat/ok-name_1", "a@b", &max_branch] {
        let input = minimal_fuzz_config()
            .replace("default_branch = \"main\"", &format!("default_branch = \"{good}\""));
        assert!(project_config::parse(&input).is_ok(), "expected valid branch {good:?}");
    }

    let over_branch = "a".repeat(project_config::BRANCH_MAX_LEN + 1);
    for bad in [
        "",
        "-flag",
        "--upload-pack=evil",
        "@",
        "main@{0}",
        "/lead",
        "trail/",
        "a//b",
        ".hidden",
        "a/.hidden",
        "trail.",
        "a./b",
        "main..bad",
        "main.lock",
        "a/b.lock/c",
        "has space",
        "bad~1",
        "bad^1",
        "bad:1",
        "bad?1",
        "bad*1",
        "bad[1",
        &over_branch,
    ] {
        let input = minimal_fuzz_config()
            .replace("default_branch = \"main\"", &format!("default_branch = \"{bad}\""));
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidDefaultBranch { value: bad.to_owned() }],
            "expected invalid branch {bad:?}",
        );
    }
}

#[test]
fn validates_oci_images_tags_and_digests_strictly() {
    let sha256 = "0123456789abcdef".repeat(4);
    let sha512 = "0123456789abcdef".repeat(8);
    let max_tag = "a".repeat(128);
    let exact_image_tag = "a".repeat(project_config::IMAGE_MAX_LEN - "ghcr.io/o/r:".len());
    for good in [
        "ubuntu:24.04",
        &format!("ubuntu@sha256:{sha256}"),
        "org/app:v1.0_rc-1",
        "ghcr.io/app:main",
        "ghcr.io/lorenzolfm/elo-fuzz:main",
        "GHCR.IO/lorenzolfm/elo-fuzz:main",
        "localhost:5000/org/app:v1",
        &format!("localhost:5000/org/app@sha256:{sha256}"),
        &format!("ghcr.io/o/r:{max_tag}"),
        &format!("ghcr.io/o/r@sha256:{sha256}"),
        &format!("ghcr.io/o/r@sha512:{sha512}"),
        &format!("ghcr.io/o/r:v1@sha256:{sha256}"),
        &format!("ghcr.io/o/r@sha256-test_1.2+a:{sha256}"),
    ] {
        let input = minimal_fuzz_config().replace("ghcr.io/lorenzolfm/sample-fuzz:main", good);
        assert!(project_config::parse(&input).is_ok(), "expected valid image {good:?}");
    }
    let exact_image_input = minimal_fuzz_config().replace(
        "ghcr.io/lorenzolfm/sample-fuzz:main",
        &format!(
            "ghcr.io/{}/r:main",
            "a".repeat(project_config::IMAGE_MAX_LEN - "ghcr.io//r:main".len())
        ),
    );
    assert!(project_config::parse(&exact_image_input).is_ok());
    assert!(exact_image_tag.len() > 128);

    let over_image = format!(
        "ghcr.io/{}/r:main",
        "a".repeat(project_config::IMAGE_MAX_LEN - "ghcr.io//r:main".len() + 1),
    );
    let over_tag = format!("ghcr.io/o/r:{}", "a".repeat(129));
    let short_sha256 = "0123456789abcdef".repeat(2);
    let short_sha512 = "0123456789abcdef".repeat(4);
    let short_custom = "0123456789abcdef";
    let upper_sha256 = "0123456789ABCDEF".repeat(4);
    for bad in [
        "",
        "ghcr.io/org/app",
        "ubuntu",
        "https://ghcr.io/org/app:main",
        "ghcr.io/org//app:main",
        "ghcr.io/org/app:v1..2",
        "ghcr.io/org:evil/app:main",
        "ghcr.io/org/app:bad:tag",
        "ghcr.io/Org/app:main",
        "ghcr.io/-org/app:main",
        "ghcr.io/org-/app:main",
        "a_b.io/org/app:main",
        "localhost:abc/org/app:main",
        "localhost:0/org/app:main",
        ":::/:::main",
        "ghcr.io/org/app:",
        "ghcr.io/org/app:.badtag",
        "ghcr.io/org/app:-badtag",
        "ghcr.io/org/app:bad/tag",
        "ghcr.io/org/app:bad tag",
        "ghcr.io/org/app@nodigest",
        "ghcr.io/org/app@:0123456789abcdef0123456789abcdef",
        &format!("ghcr.io/org/app@sha256:{short_sha256}"),
        &format!("ghcr.io/org/app@sha512:{short_sha512}"),
        &format!("ghcr.io/org/app@blake3:{short_custom}"),
        &format!("ghcr.io/org/app@sha256:{upper_sha256}"),
        &format!("ghcr.io/org/app@-sha256:{sha256}"),
        &format!("ghcr.io/org/app@sha256-:{sha256}"),
        &format!("ghcr.io/org/app@sha--256:{sha256}"),
        &format!("ghcr.io/org/app@SHA256:{sha256}"),
        &format!("ghcr.io/org/app@sha256:{sha256}@extra"),
        &over_tag,
        &over_image,
    ] {
        let input = minimal_fuzz_config().replace("ghcr.io/lorenzolfm/sample-fuzz:main", bad);
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidImage {
                path: String::from("fuzz_targets[0].image"),
                value: bad.to_owned(),
            }],
            "expected invalid image {bad:?}",
        );
    }
}

#[test]
fn validates_target_names_paths_flake_attrs_packages_and_scope() {
    let max_target = "a".repeat(project_config::TARGET_NAME_MAX_LEN);
    let over_target = "a".repeat(project_config::TARGET_NAME_MAX_LEN + 1);
    assert!(
        project_config::parse(
            &minimal_fuzz_config().replace("\"parser\"", &format!("\"{max_target}\""))
        )
        .is_ok()
    );
    for bad in ["", "1bad", "Bad", "bad-", "bad_", "bad.dot", &over_target] {
        let input = minimal_fuzz_config().replace("\"parser\"", &format!("\"{bad}\""));
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidTargetName {
                path: String::from("fuzz_targets[0].name"),
                value: bad.to_owned(),
            }],
            "target name {bad:?}",
        );
    }

    let max_path = format!("/{}", "a".repeat(project_config::CONTAINER_PATH_MAX_LEN - 1));
    let over_path = format!("/{}", "a".repeat(project_config::CONTAINER_PATH_MAX_LEN));
    assert!(
        project_config::parse(&minimal_fuzz_config().replace("/targets/parser", &max_path)).is_ok()
    );
    for bad in ["", "/", "relative/path", "/a/", "/a//b", "/a/./b", "/a/../b", "/a b", &over_path] {
        let input = minimal_fuzz_config().replace("/targets/parser", bad);
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidBinaryPath {
                path: String::from("fuzz_targets[0].binary"),
                value: bad.to_owned(),
            }],
            "binary path {bad:?}",
        );
    }

    let max_attr = "a".repeat(project_config::NIX_FLAKE_ATTR_MAX_LEN);
    let over_attr = "a".repeat(project_config::NIX_FLAKE_ATTR_MAX_LEN + 1);
    for good in ["elo-fuzz-image", "_attr.x86_64-linux.pkg", &max_attr] {
        let input = format!("{}\nnix_flake_attr = \"{good}\"\n", minimal_fuzz_config());
        assert!(project_config::parse(&input).is_ok(), "flake attr {good:?}");
    }
    for bad in ["", "-flag", ".lead", "trail.", "a..b", "a#b", "a/b", "has space", &over_attr] {
        let input = format!("{}\nnix_flake_attr = \"{bad}\"\n", minimal_fuzz_config());
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidNixFlakeAttr {
                path: String::from("fuzz_targets[0].nix_flake_attr"),
                value: bad.to_owned(),
            }],
            "flake attr {bad:?}",
        );
    }

    let max_pkg = "a".repeat(project_config::PACKAGE_NAME_MAX_LEN);
    let over_pkg = "a".repeat(project_config::PACKAGE_NAME_MAX_LEN + 1);
    for good in ["elo", "my_crate-1", &max_pkg] {
        let input = format!("{}\npackage = \"{good}\"\n", minimal_mutation_config());
        assert!(project_config::parse(&input).is_ok(), "package {good:?}");
    }
    for bad in ["", "9bad", "_bad", "bad.pkg", &over_pkg] {
        let input = format!("{}\npackage = \"{bad}\"\n", minimal_mutation_config());
        let error = project_config::parse(&input).unwrap_err();
        assert_eq!(
            error.into_vec(),
            vec![project_config::ValidationError::InvalidPackageName {
                path: String::from("mutation_targets[0].package"),
                value: bad.to_owned(),
            }],
            "package {bad:?}",
        );
    }

    let max_arg = "a".repeat(project_config::SCOPE_ARG_MAX_LEN);
    let over_arg = "a".repeat(project_config::SCOPE_ARG_MAX_LEN + 1);
    let ok_scope = format!("{}\nscope = [\"{max_arg}\"]\n", minimal_mutation_config());
    assert!(project_config::parse(&ok_scope).is_ok());
    for bad in ["", "   ", "bad\\u0007arg", &over_arg] {
        let input = format!("{}\nscope = [\"{bad}\"]\n", minimal_mutation_config());
        let error = project_config::parse(&input).unwrap_err();
        assert!(
            matches!(
                error.as_ref(),
                [project_config::ValidationError::InvalidScopeArg { path, .. }]
                    if path == "mutation_targets[0].scope[0]"
            ),
            "scope arg {bad:?}: {error:?}",
        );
    }
}

#[test]
fn collects_all_semantic_errors_in_one_pass_and_formats_display() {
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

    let error = project_config::parse(input).unwrap_err();
    assert_eq!(
        error.as_ref(),
        [
            project_config::ValidationError::InvalidRepoUrl {
                value: String::from("http://github.com/lorenzolfm/elo"),
            },
            project_config::ValidationError::InvalidDefaultBranch {
                value: String::from("main..bad"),
            },
            project_config::ValidationError::InvalidDescription,
            project_config::ValidationError::DuplicateTriggerBranch {
                path: String::from("triggers.branches[1]"),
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

    let combined = error.to_string();
    for item in error.iter() {
        let message = item.to_string();
        assert_ne!(message, "");
        assert!(combined.contains(&message));
    }
}

#[test]
fn rejects_too_many_trigger_branches_and_scope_args() {
    let ok_branches: Vec<String> =
        (0..project_config::TRIGGER_BRANCHES_MAX).map(|index| format!("\"b{index}\"")).collect();
    let ok_scope: Vec<String> =
        (0..project_config::SCOPE_ARGS_MAX).map(|index| format!("\"arg{index}\"")).collect();
    let ok_input = format!(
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
        ok_branches.join(", "),
        ok_scope.join(", "),
    );
    assert!(project_config::parse(&ok_input).is_ok());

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

    let error = project_config::parse(&input).unwrap_err();
    assert_eq!(
        error.into_vec(),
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
