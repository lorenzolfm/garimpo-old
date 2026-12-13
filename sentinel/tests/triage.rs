const OWN: &str = "sentinel-bot";

fn now() -> time::OffsetDateTime {
    time::OffsetDateTime::UNIX_EPOCH + time::Duration::seconds(1_797_122_400)
}

fn config(
    max_opened_per_day: u32,
    max_comments_per_sweep: u32,
) -> Result<sentinel::config::Config, sentinel::config::ParseError> {
    sentinel::config::parse(&format!(
        r#"
[sentinel]
default_repo = "acme/ops"
max_opened_per_sweep = 5
max_opened_per_day = {max_opened_per_day}
max_comments_per_sweep = {max_comments_per_sweep}
recurrence_after_hours = 24

[[alert_probe]]
name = "alerts"
"#
    ))
}

fn alert(
    config: &sentinel::config::Config,
    name: &str,
) -> Result<sentinel::finding::Finding, String> {
    let body = serde_json::json!([{
        "labels": {"alertname": name},
        "startsAt": "2026-12-12T00:00:00Z",
        "status": {"state": "active"},
    }])
    .to_string();
    let alerts =
        sentinel::sources::parse_alerts(body.as_bytes()).map_err(|error| error.to_string())?;
    let probe = config.alert_probes().first().ok_or("no alert probe")?;
    sentinel::detect::alerts(probe, &alerts, now())
        .into_iter()
        .next()
        .ok_or_else(|| format!("{name} was not taken"))
}

struct Issue {
    state: &'static str,
    reason: Option<&'static str>,
    created: time::OffsetDateTime,
    updated: time::OffsetDateTime,
}

impl Issue {
    fn open(created: time::OffsetDateTime, updated: time::OffsetDateTime) -> Self {
        Self { state: "open", reason: None, created, updated }
    }

    fn entry(
        &self,
        finding: &sentinel::finding::Finding,
        number: u64,
    ) -> Result<sentinel::ledger::LedgerEntry, String> {
        let repo = sentinel::config::Repo::parse("acme/ops")?;
        let body = format!(
            "words\n\n{}\n",
            sentinel::ledger::marker(finding.fingerprint(), finding.probe())
        );
        let url = format!("https://github.com/acme/ops/issues/{number}");
        sentinel::ledger::entry(
            &sentinel::ledger::IssueSnapshot {
                repo: &repo,
                number,
                url: &url,
                author: OWN,
                body: &body,
                has_label: true,
                is_pull_request: false,
                state: self.state,
                state_reason: self.reason,
                created_at: self.created,
                updated_at: self.updated,
            },
            OWN,
        )
        .map_err(|skipped| format!("{skipped:?}"))
    }
}

#[test]
fn holds_explain_themselves_in_one_line() {
    let cases = [
        (
            sentinel::triage::Hold::Muted { reason: "noisy".to_owned() },
            "muted in sentinel.toml: noisy",
        ),
        (
            sentinel::triage::Hold::MutedByHuman { repo: "acme/ops".to_owned(), number: 7 },
            "muted: acme/ops#7 was closed as not planned",
        ),
        (sentinel::triage::Hold::BelowSeverity, "below min_severity"),
        (sentinel::triage::Hold::SweepBudget, "max_opened_per_sweep reached"),
        (sentinel::triage::Hold::DayBudget, "max_opened_per_day reached"),
        (sentinel::triage::Hold::CommentBudget, "max_comments_per_sweep reached"),
    ];
    for (hold, text) in cases {
        assert_eq!(hold.to_string(), text);
    }
}

#[test]
fn each_decision_names_its_verb_and_only_opening_commenting_and_reopening_write() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let route = config.route_for(finding.subject());
    let entry = Issue::open(now(), now()).entry(&finding, 1).unwrap();
    let cases = [
        (sentinel::triage::Decision::Open { route }, "open", true),
        (sentinel::triage::Decision::Comment { entry: &entry, route }, "comment", true),
        (sentinel::triage::Decision::Reopen { entry: &entry, route }, "reopen", true),
        (sentinel::triage::Decision::Keep { entry: &entry }, "keep", false),
        (sentinel::triage::Decision::Held(sentinel::triage::Hold::DayBudget), "hold", false),
    ];
    for (decision, verb, writes) in cases {
        assert_eq!(decision.verb(), verb);
        assert_eq!(decision.writes(), writes, "{verb}");
    }
}

#[test]
fn the_day_budget_counts_issues_created_after_a_day_ago_and_up_to_now() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let second = time::Duration::SECOND;
    let created = [
        now() - time::Duration::DAY * 2,
        now() - time::Duration::DAY,
        now() - time::Duration::DAY + second,
        now(),
        now() + second,
    ];
    let ledger: Vec<sentinel::ledger::LedgerEntry> = created
        .iter()
        .zip(1..)
        .map(|(at, number)| Issue::open(*at, now()).entry(&finding, number).unwrap())
        .collect();
    let plan = sentinel::triage::plan(&[], &ledger, &config, now());
    assert_eq!(plan.opened_last_day(), 2);
}

#[test]
fn an_open_issue_is_commented_on_once_exactly_recurrence_after_has_passed() {
    let config = config(10, 5).unwrap();
    let found = [alert(&config, "disk-full").unwrap()];
    let decide = |updated: time::OffsetDateTime| {
        let ledger =
            [Issue::open(now() - time::Duration::DAY * 3, updated).entry(&found[0], 1).unwrap()];
        sentinel::triage::plan(&found, &ledger, &config, now()).items()[0].decision.verb()
    };
    assert_eq!(decide(now() - time::Duration::DAY), "comment");
    assert_eq!(decide(now() - time::Duration::DAY + time::Duration::SECOND), "keep");
}

#[test]
fn comments_past_the_sweep_budget_are_held() {
    let config = config(10, 2).unwrap();
    let found: Vec<sentinel::finding::Finding> =
        ["a", "b", "c"].iter().map(|name| alert(&config, name).unwrap()).collect();
    let stale = Issue::open(now() - time::Duration::DAY * 3, now() - time::Duration::DAY * 2);
    let ledger: Vec<sentinel::ledger::LedgerEntry> = found
        .iter()
        .zip(1..)
        .map(|(finding, number)| stale.entry(finding, number).unwrap())
        .collect();
    let plan = sentinel::triage::plan(&found, &ledger, &config, now());
    let verbs: Vec<&str> = plan.items().iter().map(|item| item.decision.verb()).collect();
    assert_eq!(verbs, ["comment", "comment", "hold"]);
    assert_eq!(
        plan.items()[2].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::CommentBudget)
    );
    assert_eq!(plan.tally().commented, 2);
}

#[test]
fn an_opening_that_would_reach_past_the_day_budget_is_held() {
    let config = config(3, 5).unwrap();
    let opened_today: Vec<sentinel::ledger::LedgerEntry> = ["old-a", "old-b"]
        .iter()
        .zip(1..)
        .map(|(name, number)| {
            let finding = alert(&config, name).unwrap();
            Issue::open(now() - time::Duration::HOUR, now()).entry(&finding, number).unwrap()
        })
        .collect();
    let found = [alert(&config, "new-a").unwrap(), alert(&config, "new-b").unwrap()];
    let plan = sentinel::triage::plan(&found, &opened_today, &config, now());
    let verbs: Vec<&str> = plan.items().iter().map(|item| item.decision.verb()).collect();
    assert_eq!(verbs, ["open", "hold"]);
    assert_eq!(
        plan.items()[1].decision,
        sentinel::triage::Decision::Held(sentinel::triage::Hold::DayBudget)
    );
}

#[test]
fn a_ledger_entry_keeps_the_issue_url_number_state_and_times() {
    let config = config(10, 5).unwrap();
    let finding = alert(&config, "disk-full").unwrap();
    let created = now() - time::Duration::DAY;
    let issue = Issue { state: "closed", reason: Some("completed"), created, updated: now() };
    let entry = issue.entry(&finding, 42).unwrap();
    assert_eq!(entry.url(), "https://github.com/acme/ops/issues/42");
    assert_eq!(entry.number(), 42);
    assert_eq!(entry.repo().to_string(), "acme/ops");
    assert_eq!(entry.state(), sentinel::ledger::IssueState::ClosedCompleted);
    assert_eq!(entry.fingerprint(), finding.fingerprint());
    assert_eq!(entry.probe(), finding.probe());
    assert_eq!(entry.created_at(), created);
    assert_eq!(entry.updated_at(), now());
}

#[test]
fn the_longest_marker_a_probe_name_allows_round_trips() {
    let fingerprint = sentinel::fingerprint::Fingerprint::parse("0123456789abcdef").unwrap();
    let name = "p".repeat(sentinel::config::PROBE_NAME_MAX_LEN);
    let probe = sentinel::config::ProbeName::parse(&name).unwrap();
    let marker = sentinel::ledger::marker(fingerprint, &probe);
    assert_eq!(
        marker,
        format!("<!-- garimpo-sentinel:v1 fingerprint=0123456789abcdef probe={name} -->")
    );
    assert_eq!(
        sentinel::ledger::parse_marker(&format!("body\n\n{marker}\n")),
        Some((fingerprint, probe))
    );
}
