const HOMELAB: &str = include_str!("../../examples/sentinel-homelab.toml");

const MINIMAL: &str = r#"
[sentinel]
default_repo = "lorenzolfm/homelab"

[[alert_probe]]
name = "alerts"
"#;

fn errors(input: &str) -> Vec<sentinel::config::ValidationError> {
    sentinel::config::parse(input).err().map_or_else(Vec::new, |error| error.errors().to_vec())
}

fn invalid_paths(input: &str) -> Vec<String> {
    errors(input)
        .into_iter()
        .filter_map(|error| match error {
            sentinel::config::ValidationError::Invalid { path, .. }
            | sentinel::config::ValidationError::OutOfBounds { path, .. }
            | sentinel::config::ValidationError::Duplicate { path, .. }
            | sentinel::config::ValidationError::TooMany { path, .. } => Some(path),
            _ => None,
        })
        .collect()
}

#[test]
fn the_homelab_example_parses_with_its_routes_probes_and_mutes() {
    let config = sentinel::config::parse(HOMELAB).unwrap();
    assert_eq!(config.policy().default_repo().to_string(), "lorenzolfm/homelab");
    assert_eq!(config.policy().default_evidence(), sentinel::config::EvidencePolicy::Raw);
    assert_eq!(config.policy().max_opened_per_sweep(), 3);
    assert_eq!(config.policy().max_opened_per_day(), 10);
    assert_eq!(config.routes().len(), 4);
    assert_eq!(config.metric_probes().len(), 3);
    assert_eq!(config.log_probes().len(), 1);
    assert_eq!(config.alert_probes().len(), 1);
    assert_eq!(config.mutes().len(), 2);
    let repos: Vec<String> = config.repos().iter().map(ToString::to_string).collect();
    assert_eq!(
        repos,
        [
            "lorenzolfm/despesas",
            "lorenzolfm/elo",
            "lorenzolfm/garimpo",
            "lorenzolfm/homelab",
            "lorenzolfm/serialmint",
        ]
    );
}

#[test]
fn defaults_fill_in_what_a_minimal_file_leaves_out() {
    let config = sentinel::config::parse(MINIMAL).unwrap();
    let policy = config.policy();
    assert_eq!(policy.min_severity(), sentinel::finding::Severity::Warning);
    assert_eq!(policy.max_opened_per_sweep(), 3);
    assert_eq!(policy.max_opened_per_day(), 10);
    assert_eq!(policy.max_comments_per_sweep(), 5);
    assert_eq!(policy.recurrence_after(), time::Duration::hours(24));
    assert_eq!(policy.default_evidence(), sentinel::config::EvidencePolicy::Templates);
    assert!(policy.grafana_url().is_none());
    let probe = &config.alert_probes()[0];
    assert_eq!(probe.min_active_minutes(), 0);
    let identity: Vec<&str> =
        probe.identity_labels().iter().map(sentinel::config::LabelName::as_str).collect();
    assert_eq!(identity, ["alertname"]);
}

#[test]
fn routes_match_in_order_with_wildcards_and_fall_back_to_the_default_repo() {
    let config = sentinel::config::parse(HOMELAB).unwrap();
    let repo = |subject: &str| {
        let subject = sentinel::finding::Subject::from_label(Some(subject));
        config.route_for(&subject).repo.to_string()
    };
    assert_eq!(repo("garimpo"), "lorenzolfm/garimpo");
    assert_eq!(repo("garimpo-web"), "lorenzolfm/garimpo");
    assert_eq!(repo("elo-signet"), "lorenzolfm/elo");
    assert_eq!(repo("elo"), "lorenzolfm/elo");
    assert_eq!(repo("eloquent"), "lorenzolfm/homelab");
    assert_eq!(repo("attic"), "lorenzolfm/homelab");
    let subject = sentinel::finding::Subject::from_label(Some("elo-testnet4"));
    let route = config.route_for(&subject);
    assert_eq!(route.evidence, sentinel::config::EvidencePolicy::Templates);
    assert_eq!(route.labels[0].as_str(), "ops");
}

#[test]
fn the_sentinel_table_is_required() {
    let found = errors("[[alert_probe]]\nname = \"alerts\"\n");
    assert!(found.iter().any(|error| matches!(
        error,
        sentinel::config::ValidationError::Invalid { path, .. } if path == "sentinel"
    )));
}

#[test]
fn a_file_without_probes_is_refused() {
    let found = errors("[sentinel]\ndefault_repo = \"a/b\"\n");
    assert!(found.contains(&sentinel::config::ValidationError::NoProbes));
}

#[test]
fn unknown_fields_are_refused_so_typos_surface() {
    let found = errors(&format!("{MINIMAL}\nmax_opened_per_swep = 3\n"));
    assert!(matches!(found[0], sentinel::config::ValidationError::Syntax { .. }));
}

#[test]
fn every_error_is_collected_in_one_pass() {
    let input = r#"
[sentinel]
default_repo = "not a repo"
grafana_url = "ftp://grafana"
max_opened_per_sweep = 51
recurrence_after_hours = 0

[[route]]
subjects = []
repo = "a/b"
labels = ["has,comma"]

[[metric_probe]]
name = "Bad Name"
datasource_uid = "mimir"
promql = ""
op = ">"
threshold = 1
identity_labels = ["ok", "ok"]
subject_label = "1abc"
title = "{nope"

[[log_probe]]
name = "logs"
datasource_uid = "loki"
selector = 'namespace="default"'
window_minutes = 120
baseline_offset_hours = 1
spike_ratio = 0.5

[[mute]]
reason = "no target"

[[mute]]
probe = "missing"
reason = "unknown probe"
"#;
    let paths = invalid_paths(input);
    for expected in [
        "sentinel.default_repo",
        "sentinel.grafana_url",
        "sentinel.max_opened_per_sweep",
        "sentinel.recurrence_after_hours",
        "route[0].subjects",
        "route[0].labels[0]",
        "metric_probe[0].name",
        "metric_probe[0].promql",
        "metric_probe[0].identity_labels[1]",
        "metric_probe[0].subject_label",
        "metric_probe[0].title",
        "log_probe[0].selector",
        "log_probe[0].baseline_offset_hours",
        "log_probe[0].spike_ratio",
        "mute[0]",
        "mute[1].probe",
    ] {
        assert!(paths.iter().any(|path| path == expected), "{expected} missing from {paths:?}");
    }
}

#[test]
fn probe_names_are_unique_across_kinds() {
    let input = r#"
[sentinel]
default_repo = "a/b"

[[alert_probe]]
name = "same"

[[log_probe]]
name = "same"
datasource_uid = "loki"
selector = '{namespace="default"}'
"#;
    assert!(errors(input).iter().any(|error| matches!(
        error,
        sentinel::config::ValidationError::Duplicate { value, .. } if value == "same"
    )));
}

#[test]
fn a_file_over_the_byte_cap_is_refused_before_parsing() {
    let input = "#".repeat(sentinel::config::CONFIG_BYTES_MAX + 1);
    assert!(matches!(errors(&input)[0], sentinel::config::ValidationError::TooLarge { .. }));
}

#[test]
fn repositories_follow_github_naming_rules() {
    for good in ["lorenzolfm/garimpo", "a-b/c.d_e", "x/.github"] {
        assert!(sentinel::config::Repo::parse(good).is_ok(), "{good}");
    }
    for bad in ["garimpo", "/x", "a/", "-a/b", "a/..", "a b/c", "a/b/c", &"a".repeat(40)] {
        let bad = if bad.contains('/') { bad.to_owned() } else { format!("{bad}/x") };
        let bad = if bad.starts_with("garimpo") { "garimpo".to_owned() } else { bad };
        assert!(sentinel::config::Repo::parse(&bad).is_err(), "{bad}");
    }
}

#[test]
fn a_stream_selector_gains_the_subject_label_escaped() {
    let input = r#"
[sentinel]
default_repo = "a/b"

[[log_probe]]
name = "logs"
datasource_uid = "loki"
selector = '{namespace="default", }'
"#;
    let config = sentinel::config::parse(input).unwrap();
    let probe = &config.log_probes()[0];
    assert_eq!(
        probe.selector().with_label(probe.subject_label(), "we\"ird\\name"),
        r#"{namespace="default", service_name="we\"ird\\name"}"#
    );
}

#[test]
fn comparisons_never_breach_on_nan() {
    let above = sentinel::config::Comparison::Above;
    assert!(above.breaches(2.0, 1.0));
    assert!(!above.breaches(1.0, 1.0));
    assert!(sentinel::config::Comparison::AtLeast.breaches(1.0, 1.0));
    assert!(sentinel::config::Comparison::Below.breaches(0.5, 1.0));
    assert!(sentinel::config::Comparison::AtMost.breaches(1.0, 1.0));
    for comparison in [
        sentinel::config::Comparison::Above,
        sentinel::config::Comparison::AtLeast,
        sentinel::config::Comparison::Below,
        sentinel::config::Comparison::AtMost,
    ] {
        assert!(!comparison.breaches(f64::NAN, 0.0));
        assert!(!comparison.breaches(f64::INFINITY, 0.0));
    }
}

#[test]
fn values_print_without_noise() {
    assert_eq!(sentinel::config::format_value(4.0), "4");
    assert_eq!(sentinel::config::format_value(1.071_428_571), "1.071");
    assert_eq!(sentinel::config::format_value(0.5), "0.5");
    assert_eq!(sentinel::config::format_value(f64::NAN), "NaN");
}

proptest::proptest! {
    #[test]
    fn a_pattern_without_wildcards_matches_only_itself(
        pattern in "[a-z0-9-]{1,20}",
        other in "[a-z0-9-]{1,20}",
    ) {
        let input = format!(
            "[sentinel]\ndefault_repo = \"a/b\"\n[[route]]\nsubjects = [\"{pattern}\"]\n\
             repo = \"c/d\"\n[[alert_probe]]\nname = \"alerts\"\n"
        );
        let config = sentinel::config::parse(&input).unwrap();
        let subject = sentinel::finding::Subject::from_label(Some(&other));
        let routed = config.route_for(&subject).repo.to_string() == "c/d";
        proptest::prop_assert_eq!(routed, pattern == other);
    }

    #[test]
    fn a_trailing_wildcard_matches_every_extension(
        prefix in "[a-z]{1,10}",
        suffix in "[a-z0-9-]{0,10}",
    ) {
        let input = format!(
            "[sentinel]\ndefault_repo = \"a/b\"\n[[route]]\nsubjects = [\"{prefix}*\"]\n\
             repo = \"c/d\"\n[[alert_probe]]\nname = \"alerts\"\n"
        );
        let config = sentinel::config::parse(&input).unwrap();
        let subject = sentinel::finding::Subject::from_label(Some(&format!("{prefix}{suffix}")));
        proptest::prop_assert_eq!(config.route_for(&subject).repo.to_string(), "c/d");
    }
}

#[test]
fn a_selector_may_hold_pipes_inside_quotes_but_not_a_pipeline() {
    let with = |selector: &str| {
        format!(
            "[sentinel]\ndefault_repo = \"a/b\"\n[[log_probe]]\nname = \"logs\"\n\
             datasource_uid = \"loki\"\nselector = '{selector}'\n"
        )
    };
    assert!(sentinel::config::parse(&with(r#"{namespace=~"a|b"}"#)).is_ok());
    assert!(sentinel::config::parse(&with(r#"{app="x\"|y"}"#)).is_ok());
    assert!(sentinel::config::parse(&with(r#"{app="x"} |= "boom""#)).is_err());
    assert!(sentinel::config::parse(&with(r#"{app="x}"#)).is_err());
}
