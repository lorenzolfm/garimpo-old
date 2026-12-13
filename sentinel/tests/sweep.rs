const HOMELAB: &str = include_str!("../../examples/sentinel-homelab.toml");
const OWN: &str = "garimpo-sentinel[bot]";

fn config() -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(HOMELAB)
}

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn labels(pairs: &[(&str, &str)]) -> std::collections::BTreeMap<String, String> {
    pairs.iter().map(|(key, value)| ((*key).to_owned(), (*value).to_owned())).collect()
}

fn stuck_findings(config: &sentinel::config::Config) -> Vec<sentinel::finding::Finding> {
    let probe = &config.metric_probes()[0];
    let samples = vec![
        sentinel::sources::Sample::new(
            labels(&[
                ("namespace", "default"),
                ("container", "garimpo-web"),
                ("reason", "ImagePullBackOff"),
            ]),
            1.0,
        ),
        sentinel::sources::Sample::new(
            labels(&[
                ("namespace", "default"),
                ("container", "garimpo"),
                ("reason", "ContainerCreating"),
            ]),
            1.0,
        ),
        sentinel::sources::Sample::new(
            labels(&[("namespace", "default"), ("container", "fine"), ("reason", "x")]),
            0.0,
        ),
    ];
    sentinel::detect::metric(probe, &samples)
}

fn alert_finding(
    config: &sentinel::config::Config,
    name: &str,
    severity: &str,
) -> Result<sentinel::finding::Finding, String> {
    let body = format!(
        r#"[{{"labels":{{"alertname":"{name}","severity":"{severity}","instance":"homelab-0"}},
             "annotations":{{"summary":"it is bad"}},"startsAt":"2026-12-12T20:00:00Z",
             "status":{{"state":"active"}}}}]"#
    );
    let alerts =
        sentinel::sources::parse_alerts(body.as_bytes()).map_err(|error| error.to_string())?;
    let found = sentinel::detect::alerts(&config.alert_probes()[0], &alerts, now());
    assert_eq!(found.len(), 1);
    found.into_iter().next().ok_or_else(|| "no finding".to_owned())
}

struct Issue {
    repo: sentinel::config::Repo,
    body: String,
    author: &'static str,
    state: &'static str,
    reason: Option<&'static str>,
    created: time::OffsetDateTime,
    updated: time::OffsetDateTime,
}

impl Issue {
    fn about(finding: &sentinel::finding::Finding) -> Result<Self, &'static str> {
        Ok(Self {
            repo: sentinel::config::Repo::parse("lorenzolfm/garimpo")?,
            body: format!(
                "words\n\n{}\n",
                sentinel::ledger::marker(finding.fingerprint(), finding.probe())
            ),
            author: OWN,
            state: "open",
            reason: None,
            created: now() - time::Duration::days(3),
            updated: now() - time::Duration::days(2),
        })
    }

    fn entry(
        &self,
        number: u64,
    ) -> Result<sentinel::ledger::LedgerEntry, sentinel::ledger::Skipped> {
        sentinel::ledger::entry(
            &sentinel::ledger::IssueSnapshot {
                repo: &self.repo,
                number,
                url: "https://github.com/lorenzolfm/garimpo/issues/1",
                author: self.author,
                body: &self.body,
                has_label: true,
                is_pull_request: false,
                state: self.state,
                state_reason: self.reason,
                created_at: self.created,
                updated_at: self.updated,
            },
            OWN,
        )
    }
}

#[test]
fn metric_breaches_become_findings_with_label_titles() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    assert_eq!(found.len(), 2);
    assert_eq!(found[0].subject().as_str(), "garimpo-web");
    assert_eq!(found[0].title(), "stuck in ImagePullBackOff for at least 30 minutes");
    assert_eq!(found[0].kind(), sentinel::finding::ProbeKind::Metric);
    assert_ne!(found[0].fingerprint(), found[1].fingerprint());
}

#[test]
fn fingerprints_ignore_values_and_label_order() {
    let config = config().unwrap();
    let probe = &config.metric_probes()[1];
    let sample = |value: f64, extra: &str| {
        sentinel::sources::Sample::new(
            labels(&[("namespace", "default"), ("container", "elo"), ("pod", extra)]),
            value,
        )
    };
    let first = sentinel::detect::metric(probe, &[sample(3.0, "elo-1")]);
    let second = sentinel::detect::metric(probe, &[sample(9.0, "elo-2")]);
    assert_eq!(first[0].fingerprint(), second[0].fingerprint());
    assert_eq!(first[0].title(), "restarted 3 times in the last hour");
}

#[test]
fn logs_are_flagged_when_new_or_spiking_and_never_when_steady() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let count = |service: &str, value: f64| {
        sentinel::sources::Sample::new(labels(&[("service_name", service)]), value)
    };
    let current = [
        count("attic", 26.0),
        count("grafana", 253.0),
        count("quiet", 5.0),
        count("steady", 100.0),
    ];
    let baseline = [count("grafana", 50.0), count("steady", 90.0)];
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let flagged: Vec<(&str, sentinel::finding::LogVerdict)> =
        flags.iter().map(|flag| (flag.subject().as_str(), flag.verdict())).collect();
    assert_eq!(
        flagged,
        [
            ("attic", sentinel::finding::LogVerdict::New),
            ("grafana", sentinel::finding::LogVerdict::Spike),
        ]
    );
}

#[test]
fn a_log_finding_carries_templates_and_both_queries() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let flags = sentinel::detect::log_flags(
        probe,
        &[sentinel::sources::Sample::new(labels(&[("service_name", "attic")]), 30.0)],
        &[],
    );
    let body = br#"{"status":"success","data":{"resultType":"streams","result":[
        {"stream":{},"values":[
          ["3","ERROR attic_server::error: Database error: Connection pool timed out"],
          ["2","ERROR response failed latency=171521 ms"],
          ["1","ERROR attic_server::error: Database error: Connection pool timed out"]]}]}}"#;
    let lines = sentinel::sources::parse_streams(body).unwrap();
    let finding = sentinel::detect::log_finding(probe, &flags[0], &lines);
    assert_eq!(
        finding.title(),
        "started logging errors: ERROR attic_server::error: Database error: Connection pool timed \
         out"
    );
    let sentinel::finding::Evidence::Logs(logs) = finding.evidence() else {
        panic!("a log finding has log evidence");
    };
    assert_eq!(logs.templates()[0].count(), 2);
    let selector = r#"{namespace=~"default|garimpo"}"#;
    let levels = r#"| detected_level=~"error|critical|fatal""#;
    assert_eq!(
        logs.lines_query(),
        format!(r#"{{namespace=~"default|garimpo", service_name="attic"}} {levels}"#)
    );
    assert_eq!(
        logs.volume_query(),
        format!("sum by (service_name) (count_over_time({selector} {levels} [60m]))")
    );
    assert_eq!(
        sentinel::detect::log_volume_query(probe, true),
        format!("sum by (service_name) (count_over_time({selector} {levels} [60m] offset 24h))")
    );
}

#[test]
fn alerts_respect_state_age_and_severity_labels() {
    let config = config().unwrap();
    let body = br#"[
      {"labels":{"alertname":"young","severity":"critical"},"annotations":{},
       "startsAt":"2026-12-13T00:20:00Z","status":{"state":"active"}},
      {"labels":{"alertname":"silenced"},"annotations":{},
       "startsAt":"2026-12-12T00:00:00Z","status":{"state":"suppressed"}},
      {"labels":{"alertname":"old","severity":"critical","app":"elo"},"annotations":{},
       "startsAt":"2026-12-12T00:00:00Z","status":{"state":"active"}}
    ]"#;
    let alerts = sentinel::sources::parse_alerts(body).unwrap();
    let found = sentinel::detect::alerts(&config.alert_probes()[0], &alerts, now());
    assert_eq!(found.len(), 1);
    assert_eq!(found[0].title(), "old");
    assert_eq!(found[0].subject().as_str(), "elo");
    assert_eq!(found[0].severity(), sentinel::finding::Severity::Critical);
}

#[test]
fn a_new_finding_is_opened_in_its_routed_repo() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    let plan = sentinel::triage::plan(&found, &[], &config, now());
    assert_eq!(plan.tally().opened, 2);
    for item in plan.items() {
        let sentinel::triage::Decision::Open { route } = item.decision else {
            panic!("expected open, got {:?}", item.decision);
        };
        assert_eq!(route.repo.to_string(), "lorenzolfm/garimpo");
    }
}

#[test]
fn each_ledger_state_leads_to_its_own_decision() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    let (web, backend) = (&found[0], &found[1]);

    let open_stale = Issue::about(web).unwrap().entry(1).unwrap();
    let plan =
        sentinel::triage::plan(&found[..1], std::slice::from_ref(&open_stale), &config, now());
    assert!(matches!(plan.items()[0].decision, sentinel::triage::Decision::Comment { .. }));

    let mut fresh = Issue::about(web).unwrap();
    fresh.updated = now() - time::Duration::hours(1);
    let ledger = [fresh.entry(2).unwrap()];
    let plan = sentinel::triage::plan(&found[..1], &ledger, &config, now());
    assert!(matches!(plan.items()[0].decision, sentinel::triage::Decision::Keep { .. }));

    let mut completed = Issue::about(backend).unwrap();
    (completed.state, completed.reason) = ("closed", Some("completed"));
    let ledger = [completed.entry(3).unwrap()];
    let plan = sentinel::triage::plan(&found[1..], &ledger, &config, now());
    assert!(matches!(plan.items()[0].decision, sentinel::triage::Decision::Reopen { .. }));

    let mut declined = Issue::about(backend).unwrap();
    (declined.state, declined.reason) = ("closed", Some("not_planned"));
    let ledger = [declined.entry(4).unwrap()];
    let plan = sentinel::triage::plan(&found[1..], &ledger, &config, now());
    assert_eq!(
        plan.items()[0].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::MutedByHuman {
            repo: "lorenzolfm/garimpo".to_owned(),
            number: 4,
        })
    );
}

#[test]
fn an_open_issue_wins_over_an_older_closed_one() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    let mut declined = Issue::about(&found[0]).unwrap();
    (declined.state, declined.reason) = ("closed", Some("not_planned"));
    declined.created = now() - time::Duration::days(30);
    let mut open = Issue::about(&found[0]).unwrap();
    open.updated = now();
    let ledger = [declined.entry(1).unwrap(), open.entry(9).unwrap()];
    let plan = sentinel::triage::plan(&found[..1], &ledger, &config, now());
    let sentinel::triage::Decision::Keep { entry } = plan.items()[0].decision else {
        panic!("expected keep");
    };
    assert_eq!(entry.number(), 9);
}

#[test]
fn the_ledger_only_trusts_its_own_marked_issues() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    let mut forged = Issue::about(&found[0]).unwrap();
    forged.author = "someone-else";
    assert_eq!(forged.entry(1).unwrap_err(), sentinel::ledger::Skipped::OtherAuthor);
    let mut unmarked = Issue::about(&found[0]).unwrap();
    unmarked.body = "no marker here".to_owned();
    assert_eq!(unmarked.entry(1).unwrap_err(), sentinel::ledger::Skipped::NoMarker);
    let mut quoted = Issue::about(&found[0]).unwrap();
    quoted.body = format!("{}\nbut then a human wrote more", quoted.body);
    assert_eq!(quoted.entry(1).unwrap_err(), sentinel::ledger::Skipped::NoMarker);
}

#[test]
fn budgets_hold_the_overflow_and_criticals_go_first() {
    let config = config().unwrap();
    let mut found: Vec<sentinel::finding::Finding> = (0..5)
        .map(|index| alert_finding(&config, &format!("warning-{index}"), "warning").unwrap())
        .collect();
    found.push(alert_finding(&config, "the-critical-one", "critical").unwrap());
    let plan = sentinel::triage::plan(&found, &[], &config, now());
    assert_eq!(plan.tally().opened, 3);
    assert_eq!(plan.tally().held, 3);
    assert_eq!(plan.items()[0].finding.title(), "the-critical-one");
    assert!(matches!(plan.items()[0].decision, sentinel::triage::Decision::Open { .. }));
    assert_eq!(
        plan.items()[5].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::SweepBudget)
    );
}

#[test]
fn the_day_budget_counts_issues_opened_in_the_last_24_hours() {
    let config = config().unwrap();
    let found = vec![alert_finding(&config, "new-one", "warning").unwrap()];
    let ledger: Vec<sentinel::ledger::LedgerEntry> = (0..10)
        .map(|index| {
            let other = alert_finding(&config, &format!("old-{index}"), "warning").unwrap();
            let mut issue = Issue::about(&other).unwrap();
            issue.created = now() - time::Duration::hours(2);
            issue.updated = now();
            issue.entry(index).unwrap()
        })
        .collect();
    let plan = sentinel::triage::plan(&found, &ledger, &config, now());
    assert_eq!(plan.opened_last_day(), 10);
    assert_eq!(
        plan.items()[0].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::DayBudget)
    );
}

#[test]
fn mutes_and_the_severity_floor_hold_before_any_budget_is_spent() {
    let config = config().unwrap();
    let info = alert_finding(&config, "chatty", "info").unwrap();
    let probe = &config.log_probes()[0];
    let flags = sentinel::detect::log_flags(
        probe,
        &[sentinel::sources::Sample::new(labels(&[("service_name", "litd")]), 125_914.0)],
        &[],
    );
    let litd = sentinel::detect::log_finding(probe, &flags[0], &[]);
    let found = vec![info, litd];
    let plan = sentinel::triage::plan(&found, &[], &config, now());
    assert_eq!(plan.tally().held, 2);
    assert!(plan.items().iter().any(|item| matches!(
        &item.decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::Muted { reason })
            if reason.starts_with("litd logs")
    )));
    assert!(plan.items().iter().any(|item| {
        item.decision == sentinel::triage::Decision::Held(sentinel::triage::Hold::BelowSeverity)
    }));
}

#[test]
fn a_rendered_issue_carries_title_labels_links_and_a_parseable_marker() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    let route = config.route_for(found[0].subject());
    let draft = sentinel::render::issue(
        &found[0],
        route,
        sentinel::render::Context {
            grafana_url: config.policy().grafana_url(),
            evidence: route.evidence,
            now: now(),
        },
    );
    assert_eq!(
        draft.title,
        "[sentinel] garimpo-web: stuck in ImagePullBackOff for at least 30 minutes"
    );
    assert_eq!(draft.labels, ["sentinel", "sentinel:warning", "sentinel:metric", "ops"]);
    assert!(draft.body.contains("https://grafana.lorenzo.sh/explore?schemaVersion=1"));
    assert!(draft.body.contains("kubectl -n <namespace> describe pod"));
    assert!(draft.body.contains("not planned"));
    let (fingerprint, probe) = sentinel::ledger::parse_marker(&draft.body).unwrap();
    assert_eq!(fingerprint, found[0].fingerprint());
    assert_eq!(probe.as_str(), "stuck-containers");
}

#[test]
fn raw_lines_reach_only_routes_that_allow_them() {
    let config = config().unwrap();
    let probe = &config.log_probes()[0];
    let flags = sentinel::detect::log_flags(
        probe,
        &[sentinel::sources::Sample::new(labels(&[("service_name", "elo")]), 50.0)],
        &[],
    );
    let secret = "ERROR token=hunter2hunter2 rejected for user 42";
    let body = format!(
        r#"{{"status":"success","data":{{"resultType":"streams","result":[
            {{"stream":{{}},"values":[["1","{secret}"]]}}]}}}}"#
    );
    let lines = sentinel::sources::parse_streams(body.as_bytes()).unwrap();
    let finding = sentinel::detect::log_finding(probe, &flags[0], &lines);
    let render = |evidence| {
        sentinel::render::issue(
            &finding,
            config.route_for(finding.subject()),
            sentinel::render::Context { grafana_url: None, evidence, now: now() },
        )
        .body
    };
    assert!(!render(sentinel::config::EvidencePolicy::Templates).contains(secret));
    assert!(render(sentinel::config::EvidencePolicy::Raw).contains(secret));
}

#[test]
fn hostile_text_cannot_break_out_of_code() {
    assert_eq!(sentinel::render::code("a`b"), "``a`b``");
    assert_eq!(sentinel::render::code("`edge`"), "`` `edge` ``");
    let block = sentinel::render::fenced("```\n@everyone #1\n```", "text");
    assert!(block.starts_with("````text\n"));
    assert!(block.ends_with("\n````\n"));
    assert_eq!(sentinel::render::escape("@lorenzo #42 [x](y)"), "\\@lorenzo \\#42 \\[x\\]\\(y\\)");
}

#[test]
fn comments_carry_no_marker_so_they_never_enter_the_ledger() {
    let config = config().unwrap();
    let found = stuck_findings(&config);
    let context = sentinel::render::Context {
        grafana_url: None,
        evidence: sentinel::config::EvidencePolicy::Templates,
        now: now(),
    };
    for comment in [
        sentinel::render::recurrence_comment(&found[0], context),
        sentinel::render::regression_comment(&found[0], context),
    ] {
        assert!(sentinel::ledger::parse_marker(&comment).is_none());
        assert!(comment.contains("2026-12-13"));
    }
}

#[test]
fn explore_links_round_trip_their_query() {
    let grafana = sentinel::config::GrafanaUrl::parse("https://grafana.lorenzo.sh/").unwrap();
    let url = sentinel::render::explore_url(
        &grafana,
        "loki",
        r#"{app="x"} |= "a b""#,
        now() - time::Duration::HOUR,
        now(),
    );
    assert!(url.starts_with("https://grafana.lorenzo.sh/explore?schemaVersion=1&orgId=1&panes="));
    assert!(!url.contains(' '));
    assert!(!url.contains('"'));
    assert!(url.contains("%7Bapp%3D%5C%22x%5C%22%7D"));
}

fn fail(error: impl std::fmt::Debug) -> proptest::test_runner::TestCaseError {
    proptest::test_runner::TestCaseError::fail(format!("{error:?}"))
}

fn log_lines(lines: &[String]) -> Result<Vec<sentinel::sources::LogLine>, String> {
    let values: Vec<(String, &String)> =
        lines.iter().enumerate().map(|(index, line)| (index.to_string(), line)).collect();
    let body = serde_json::json!({"status": "success", "data": {"resultType": "streams",
        "result": [{"stream": {}, "values": values}]}});
    sentinel::sources::parse_streams(body.to_string().as_bytes()).map_err(|error| error.to_string())
}

proptest::proptest! {
    #![proptest_config(proptest::prelude::ProptestConfig::with_cases(48))]

    #[test]
    fn markers_round_trip(
        bytes in proptest::array::uniform8(0_u8..),
        name in "[a-z][a-z0-9-]{0,63}",
    ) {
        let digits = b"0123456789abcdef";
        let hex: String = bytes
            .iter()
            .flat_map(|byte| [digits[usize::from(byte >> 4)], digits[usize::from(byte & 15)]])
            .map(char::from)
            .collect();
        let fingerprint = sentinel::fingerprint::Fingerprint::parse(&hex).map_err(fail)?;
        proptest::prop_assert_eq!(fingerprint.to_string(), hex);
        let probe = sentinel::config::ProbeName::parse(&name).map_err(fail)?;
        let body = format!("anything\n\n{}\n\n", sentinel::ledger::marker(fingerprint, &probe));
        let parsed = sentinel::ledger::parse_marker(&body);
        proptest::prop_assert_eq!(parsed, Some((fingerprint, probe)));
    }

    #[test]
    fn rendered_bodies_stay_under_githubs_limit(
        title in "\\PC{0,500}",
        lines in proptest::collection::vec("\\PC{0,2000}", 0..40),
    ) {
        let config = config().map_err(fail)?;
        let probe = &config.log_probes()[0];
        let flags = sentinel::detect::log_flags(
            probe,
            &[sentinel::sources::Sample::new(labels(&[("service_name", &title)]), 50.0)],
            &[],
        );
        let lines = log_lines(&lines).map_err(fail)?;
        let finding = sentinel::detect::log_finding(probe, &flags[0], &lines);
        let draft = sentinel::render::issue(
            &finding,
            config.route_for(finding.subject()),
            sentinel::render::Context {
                grafana_url: config.policy().grafana_url(),
                evidence: sentinel::config::EvidencePolicy::Raw,
                now: now(),
            },
        );
        proptest::prop_assert!(draft.body.chars().count() <= sentinel::render::BODY_MAX_CHARS);
        proptest::prop_assert!(draft.title.chars().count() <= sentinel::render::TITLE_MAX_CHARS);
        proptest::prop_assert!(!draft.title.contains('\n'));
        proptest::prop_assert!(sentinel::ledger::parse_marker(&draft.body).is_some());
    }
}
