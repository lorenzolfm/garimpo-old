const PROBES: &str = r#"
[sentinel]
default_repo = "acme/ops"

[[metric_probe]]
name = "disk-full"
datasource_uid = "mimir"
promql = "max by (host, mount) (disk_used_ratio)"
op = ">="
threshold = 0.9
subject_label = "host"
title = "disk {mount} at {value}"
runbook = "df -h"

[[log_probe]]
name = "error-logs"
datasource_uid = "loki"
selector = '{namespace="default"}'
window_minutes = 30
baseline_offset_hours = 12
min_count = 5
spike_ratio = 4.0

[[alert_probe]]
name = "grafana-alerts"
subject_labels = ["app", "alertname"]
"#;

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn config() -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(PROBES)
}

fn sample(pairs: &[(&str, &str)], value: f64) -> sentinel::sources::Sample {
    sentinel::sources::Sample::new(
        pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect(),
        value,
    )
}

fn first<T>(found: Vec<T>) -> Result<T, String> {
    found.into_iter().next().ok_or_else(|| "nothing was found".to_owned())
}

#[test]
fn severity_labels_accept_their_common_synonyms_in_any_case() {
    let parse = sentinel::finding::Severity::from_label;
    for label in ["info", "informational", "notice", " INFO "] {
        assert_eq!(parse(label), Some(sentinel::finding::Severity::Info), "{label}");
    }
    for label in ["warning", "warn", "minor", "major", "Warning"] {
        assert_eq!(parse(label), Some(sentinel::finding::Severity::Warning), "{label}");
    }
    for label in ["critical", "crit", "error", "page", "high", "CRITICAL"] {
        assert_eq!(parse(label), Some(sentinel::finding::Severity::Critical), "{label}");
    }
    for label in ["", "low", "fatal", "warnings"] {
        assert_eq!(parse(label), None, "{label}");
    }
    assert!(sentinel::finding::Severity::Info < sentinel::finding::Severity::Warning);
    assert!(sentinel::finding::Severity::Warning < sentinel::finding::Severity::Critical);
    assert_eq!(sentinel::finding::Severity::Warning.to_string(), "warning");
}

#[test]
fn a_subject_is_one_clean_line_and_blank_labels_become_unknown() {
    let subject = |value: Option<&str>| sentinel::finding::Subject::from_label(value).to_string();
    assert_eq!(subject(Some("  db\t\n1 ")), "db 1");
    assert_eq!(subject(None), "unknown");
    assert_eq!(subject(Some("")), "unknown");
    assert_eq!(subject(Some(" \t\n")), "unknown");
    assert_eq!(subject(Some("\u{200B}\u{FEFF}")), "unknown");
    let long = "s".repeat(sentinel::finding::SUBJECT_MAX_CHARS + 1);
    assert_eq!(subject(Some(&long)), long[1..]);
}

#[test]
fn one_line_folds_whitespace_and_control_runs_into_single_spaces() {
    let one_line = sentinel::finding::one_line;
    assert_eq!(one_line("a  b", 10), "a b");
    assert_eq!(one_line("a\u{7}b", 10), "a b");
    assert_eq!(one_line("a\u{1b}\u{7}\n b", 10), "a b");
    assert_eq!(one_line("  a b  ", 10), "a b");
    assert_eq!(one_line("a\u{200B}b\u{202E}c", 10), "abc");
}

#[test]
fn one_line_keeps_text_exactly_at_its_bound_and_cuts_one_character_more() {
    let one_line = sentinel::finding::one_line;
    assert_eq!(one_line("abc", 3), "abc");
    assert_eq!(one_line("abcd", 3), "abc");
    assert_eq!(one_line("ab c", 4), "ab c");
    assert_eq!(one_line("ab cd", 3), "ab");
}

#[test]
fn bounded_text_keeps_newlines_and_blanks_out_controls_and_invisibles() {
    let bounded = sentinel::finding::bounded_text;
    assert_eq!(bounded("a\u{7}b\u{200B}c\nd", 20), "a b c\nd");
    assert_eq!(bounded("a\tb", 20), "a b");
    assert_eq!(bounded("abc", 3), "abc");
    assert_eq!(bounded("abcd", 3), "abc");
}

#[test]
fn a_metric_finding_exposes_its_query_value_threshold_labels_and_runbook() {
    let config = config().unwrap();
    let samples = [sample(&[("host", "db-1"), ("mount", "/var")], 0.95)];
    let finding = first(sentinel::detect::metric(&config.metric_probes()[0], &samples)).unwrap();
    assert_eq!(finding.runbook(), Some("df -h"));
    let sentinel::finding::Evidence::Metric(metric) = finding.evidence() else {
        panic!("a metric finding has metric evidence");
    };
    assert_eq!(metric.datasource_uid(), "mimir");
    assert_eq!(metric.query(), "max by (host, mount) (disk_used_ratio)");
    assert!((metric.value() - 0.95).abs() < f64::EPSILON);
    assert_eq!(metric.comparison(), sentinel::config::Comparison::AtLeast);
    assert!((metric.threshold() - 0.9).abs() < f64::EPSILON);
    assert_eq!(
        metric.labels(),
        [("host".to_owned(), "db-1".to_owned()), ("mount".to_owned(), "/var".to_owned())]
    );
}

#[test]
fn a_log_finding_exposes_its_window_counts_and_sample_size() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let flags = sentinel::detect::log_flags(
        probe,
        &[sample(&[("service_name", "attic")], 50.0)],
        &[sample(&[("service_name", "attic")], 10.0)],
    );
    let body = br#"{"status":"success","data":{"resultType":"streams","result":[
        {"stream":{},"values":[["2","ERROR one"],["1","ERROR two"]]}]}}"#;
    let lines = sentinel::sources::parse_streams(body).unwrap();
    let finding = sentinel::detect::log_finding(probe, &first(flags).unwrap(), &lines);
    assert_eq!(finding.runbook(), None);
    let sentinel::finding::Evidence::Logs(logs) = finding.evidence() else {
        panic!("a log finding has log evidence");
    };
    assert_eq!(logs.datasource_uid(), "loki");
    assert_eq!(logs.window_minutes(), 30);
    assert_eq!(logs.baseline_offset_hours(), 12);
    assert!((logs.current() - 50.0).abs() < f64::EPSILON);
    assert!((logs.baseline() - 10.0).abs() < f64::EPSILON);
    assert_eq!(logs.verdict(), sentinel::finding::LogVerdict::Spike);
    assert_eq!(logs.sampled(), 2);
}

#[test]
fn an_alert_finding_exposes_its_name_labels_annotations_and_rule_link() {
    let config = config().unwrap();
    let body = br#"[{"labels":{"alertname":"DiskFull","app":"elo"},
        "annotations":{"summary":"disk is full","description":"line one\nline two",
                       "runbook_url":"https://wiki.example/disk"},
        "startsAt":"2026-12-12T20:00:00Z","generatorURL":"https://grafana.example/rule",
        "status":{"state":"active"}}]"#;
    let alerts = sentinel::sources::parse_alerts(body).unwrap();
    let finding =
        first(sentinel::detect::alerts(&config.alert_probes()[0], &alerts, now())).unwrap();
    assert_eq!(finding.runbook(), Some("https://wiki.example/disk"));
    let sentinel::finding::Evidence::Alert(alert) = finding.evidence() else {
        panic!("an alert finding has alert evidence");
    };
    assert_eq!(alert.alertname(), "DiskFull");
    assert_eq!(
        alert.labels(),
        [("alertname".to_owned(), "DiskFull".to_owned()), ("app".to_owned(), "elo".to_owned())]
    );
    assert_eq!(alert.summary(), Some("disk is full"));
    assert_eq!(alert.description(), Some("line one\nline two"));
    assert_eq!(alert.generator_url(), Some("https://grafana.example/rule"));
}

#[test]
fn fingerprints_parse_only_sixteen_lowercase_hex_characters_and_print_back_the_same() {
    for hex in ["0123456789abcdef", "fedcba9876543210", "f00f0ff0a55a5aa5", "0000000000000000"] {
        let fingerprint = sentinel::fingerprint::Fingerprint::parse(hex).unwrap();
        assert_eq!(fingerprint.to_string(), hex);
        assert_eq!(hex.parse::<sentinel::fingerprint::Fingerprint>(), Ok(fingerprint));
    }
    let low = sentinel::fingerprint::Fingerprint::parse("0f00000000000000").unwrap();
    let high = sentinel::fingerprint::Fingerprint::parse("f000000000000000").unwrap();
    assert!(low < high);
    for bad in ["0123456789ABCDEF", "0123456789abcde", "0123456789abcdef0", "0123456789abcdeg", ""]
    {
        let error = sentinel::fingerprint::Fingerprint::parse(bad).unwrap_err();
        assert_eq!(error.to_string(), "a fingerprint is 16 lowercase hex characters", "{bad}");
    }
}
