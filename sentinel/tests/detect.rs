const CONFIG: &str = r#"
[sentinel]
default_repo = "owner/repo"

[[metric_probe]]
name = "stuck"
datasource_uid = "mimir"
promql = 'kube_waiting > 0'
op = ">"
threshold = 0
identity_labels = ["namespace", "container", "reason"]
subject_label = "container"
title = "stuck in {reason}"

[[log_probe]]
name = "errors"
datasource_uid = "loki"
selector = '{namespace="default"}'
levels = ["error", "fatal"]
subject_label = "app"
window_minutes = 15
baseline_offset_hours = 1
min_count = 20
spike_ratio = 4.0

[[alert_probe]]
name = "alerts"
matchers = { cluster = "homelab" }
min_active_minutes = 30
identity_labels = ["alertname", "instance"]
subject_labels = ["app", "alertname"]
"#;

fn config() -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(CONFIG)
}

fn now() -> Result<time::OffsetDateTime, time::error::Parse> {
    time::OffsetDateTime::parse(
        "2026-12-12T21:00:00Z",
        &time::format_description::well_known::Rfc3339,
    )
}

fn labels(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

fn sample(pairs: &[(&str, &str)], value: f64) -> sentinel::sources::Sample {
    sentinel::sources::Sample::new(labels(pairs), value)
}

fn stuck(container: &str, reason: &str) -> sentinel::sources::Sample {
    sample(&[("namespace", "default"), ("container", container), ("reason", reason)], 1.0)
}

fn alerts(
    entries: &[(serde_json::Value, &str)],
) -> Result<Vec<sentinel::sources::Alert>, sentinel::sources::SourceError> {
    let body: Vec<serde_json::Value> = entries
        .iter()
        .map(|(labels, starts_at)| {
            serde_json::json!({"labels": labels, "annotations": {}, "startsAt": starts_at,
                "status": {"state": "active"}})
        })
        .collect();
    sentinel::sources::parse_alerts(serde_json::Value::Array(body).to_string().as_bytes())
}

#[test]
fn log_flags_mark_new_at_the_minimum_count_and_spikes_at_the_exact_ratio() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let current = [
        sample(&[("app", "new"), ("pod", "1")], 12.0),
        sample(&[("app", "new"), ("pod", "2")], 8.0),
        sample(&[("app", "quiet")], 19.0),
        sample(&[("app", "spike")], 40.0),
        sample(&[("app", "steady")], 39.0),
        sample(&[("app", "spike")], f64::INFINITY),
    ];
    let baseline = [
        sample(&[("app", "spike")], 10.0),
        sample(&[("app", "steady")], 10.0),
        sample(&[("app", "new")], f64::NAN),
    ];
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let seen: Vec<(&str, &str, f64, f64, sentinel::finding::LogVerdict)> = flags
        .iter()
        .map(|flag| {
            (
                flag.subject().as_str(),
                flag.label_value(),
                flag.current(),
                flag.baseline(),
                flag.verdict(),
            )
        })
        .collect();
    assert_eq!(
        seen,
        [
            ("new", "new", 20.0, 0.0, sentinel::finding::LogVerdict::New),
            ("spike", "spike", 40.0, 10.0, sentinel::finding::LogVerdict::Spike),
        ]
    );
}

#[test]
fn a_spike_finding_names_the_rounded_down_ratio_and_its_top_template() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let flags = sentinel::detect::log_flags(
        probe,
        &[sample(&[("app", "web")], 47.0)],
        &[sample(&[("app", "web")], 10.0)],
    );
    let body = serde_json::json!({"status": "success", "data": {"resultType": "streams",
        "result": [{"stream": {}, "values": [["2", "boom 1"], ["1", "boom 2"]]}]}});
    let lines = sentinel::sources::parse_streams(body.to_string().as_bytes()).unwrap();
    let finding = sentinel::detect::log_finding(probe, &flags[0], &lines);
    assert_eq!(finding.title(), "error logs up 4x: boom <num>");
    let sentinel::finding::Evidence::Logs(logs) = finding.evidence() else {
        panic!("a log finding has log evidence");
    };
    assert_eq!(logs.current(), 47.0);
    assert_eq!(logs.baseline(), 10.0);
    assert_eq!(logs.sampled(), 2);
}

#[test]
fn log_queries_are_exact_logql() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let levels = r#"| detected_level=~"error|fatal""#;
    assert_eq!(
        sentinel::detect::log_volume_query(probe, false),
        format!(r#"sum by (app) (count_over_time({{namespace="default"}} {levels} [15m]))"#)
    );
    assert_eq!(
        sentinel::detect::log_volume_query(probe, true),
        format!(
            r#"sum by (app) (count_over_time({{namespace="default"}} {levels} [15m] offset 1h))"#
        )
    );
    assert_eq!(
        sentinel::detect::log_lines_query(probe, "we\"b\\"),
        format!(r#"{{namespace="default", app="we\"b\\"}} {levels}"#)
    );
}

#[test]
fn metric_findings_differ_by_identity_labels_within_one_subject() {
    let config = config().unwrap();
    let found = sentinel::detect::metric(
        &config.metric_probes()[0],
        &[stuck("web", "A"), stuck("web", "B")],
    );
    let titles: Vec<&str> = found.iter().map(sentinel::finding::Finding::title).collect();
    assert_eq!(titles, ["stuck in A", "stuck in B"]);
    assert_ne!(found[0].fingerprint(), found[1].fingerprint());
}

#[test]
fn metric_evidence_keeps_labels_but_drops_internal_ones() {
    let config = config().unwrap();
    let probe = &config.metric_probes()[0];
    let samples = [sample(
        &[("__name__", "kube_waiting"), ("container", "web"), ("namespace", "default")],
        2.0,
    )];
    let found = sentinel::detect::metric(probe, &samples);
    let sentinel::finding::Evidence::Metric(evidence) = found[0].evidence() else {
        panic!("a metric finding has metric evidence");
    };
    assert_eq!(
        evidence.labels(),
        [
            ("container".to_owned(), "web".to_owned()),
            ("namespace".to_owned(), "default".to_owned()),
        ]
    );
}

#[test]
fn repeated_metric_samples_make_one_finding() {
    let config = config().unwrap();
    let found = sentinel::detect::metric(
        &config.metric_probes()[0],
        &[stuck("web", "A"), stuck("web", "A")],
    );
    assert_eq!(found.len(), 1);
}

#[test]
fn a_metric_probe_reports_at_most_its_finding_cap() {
    let config = config().unwrap();
    let samples: Vec<sentinel::sources::Sample> =
        (0..150).map(|index| stuck(&format!("c{index}"), "A")).collect();
    let found = sentinel::detect::metric(&config.metric_probes()[0], &samples);
    assert_eq!(found.len(), sentinel::detect::FINDINGS_PER_PROBE_MAX);
    assert_eq!(found[0].subject().as_str(), "c0");
}

#[test]
fn a_metric_probe_scans_twice_its_cap_before_it_stops() {
    let config = config().unwrap();
    let probe = &config.metric_probes()[0];
    let cap = sentinel::detect::FINDINGS_PER_PROBE_MAX;
    let mut within = vec![stuck("web", "A"); cap * 2 - 1];
    within.push(stuck("db", "A"));
    assert_eq!(sentinel::detect::metric(probe, &within).len(), 2);
    let mut beyond = vec![stuck("web", "A"); cap * 2];
    beyond.push(stuck("db", "A"));
    assert_eq!(sentinel::detect::metric(probe, &beyond).len(), 1);
}

#[test]
fn alerts_need_every_matcher_and_the_minimum_age() {
    let config = config().unwrap();
    let probe = &config.alert_probes()[0];
    let found = alerts(&[
        (serde_json::json!({"alertname": "exact", "cluster": "homelab"}), "2026-12-12T20:30:00Z"),
        (serde_json::json!({"alertname": "young", "cluster": "homelab"}), "2026-12-12T20:31:00Z"),
        (serde_json::json!({"alertname": "other", "cluster": "lab"}), "2026-12-12T20:00:00Z"),
        (serde_json::json!({"alertname": "unlabelled"}), "2026-12-12T20:00:00Z"),
    ])
    .unwrap();
    let findings = sentinel::detect::alerts(probe, &found, now().unwrap());
    let titles: Vec<&str> = findings.iter().map(sentinel::finding::Finding::title).collect();
    assert_eq!(titles, ["exact"]);
}

#[test]
fn every_matching_alert_becomes_a_finding_with_criticals_first() {
    let config = config().unwrap();
    let probe = &config.alert_probes()[0];
    let found = alerts(&[
        (
            serde_json::json!({"alertname": "disk", "cluster": "homelab", "instance": "a",
                "severity": "warning", "__internal": "x"}),
            "2026-12-12T20:00:00Z",
        ),
        (
            serde_json::json!({"alertname": "disk", "cluster": "homelab", "instance": "b",
                "severity": "critical"}),
            "2026-12-12T20:00:00Z",
        ),
        (
            serde_json::json!({"alertname": "disk", "cluster": "homelab", "instance": "b",
                "severity": "critical"}),
            "2026-12-12T19:00:00Z",
        ),
    ])
    .unwrap();
    let findings = sentinel::detect::alerts(probe, &found, now().unwrap());
    let seen: Vec<(sentinel::finding::Severity, &str)> = findings
        .iter()
        .map(|finding| {
            let sentinel::finding::Evidence::Alert(evidence) = finding.evidence() else {
                panic!("an alert finding has alert evidence");
            };
            let instance = evidence.labels().iter().find(|(name, _)| name == "instance");
            (finding.severity(), instance.map_or("", |(_, value)| value.as_str()))
        })
        .collect();
    assert_eq!(
        seen,
        [(sentinel::finding::Severity::Critical, "b"), (sentinel::finding::Severity::Warning, "a")]
    );
    let sentinel::finding::Evidence::Alert(evidence) = findings[1].evidence() else {
        panic!("an alert finding has alert evidence");
    };
    let names: Vec<&str> = evidence.labels().iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["alertname", "cluster", "instance", "severity"]);
}

#[test]
fn an_alert_probe_scans_twice_its_cap_before_it_stops() {
    let config = config().unwrap();
    let probe = &config.alert_probes()[0];
    let cap = sentinel::detect::FINDINGS_PER_PROBE_MAX;
    let entry = |name: &str| {
        (serde_json::json!({"alertname": name, "cluster": "homelab"}), "2026-12-12T20:00:00Z")
    };
    let mut within = vec![entry("disk"); cap * 2 - 1];
    within.push(entry("memory"));
    let found = sentinel::detect::alerts(probe, &alerts(&within).unwrap(), now().unwrap());
    assert_eq!(found.len(), 2);
    let mut beyond = vec![entry("disk"); cap * 2];
    beyond.push(entry("memory"));
    let found = sentinel::detect::alerts(probe, &alerts(&beyond).unwrap(), now().unwrap());
    assert_eq!(found.len(), 1);
}
