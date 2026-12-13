pub const SAMPLED_SUBJECTS_MAX: usize = 20;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Options {
    pub act: bool,
    pub bodies: bool,
}

#[derive(Debug)]
pub enum Error {
    Io(std::io::Error),
    Ledger(crate::sentinel::github::Error),
    Login(crate::sentinel::github::Error),
}

impl std::fmt::Display for Error {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(formatter, "writing the report: {error}"),
            Self::Ledger(error) => write!(
                formatter,
                "the ledger could not be read, so nothing can be deduplicated: {error}"
            ),
            Self::Login(error) => write!(
                formatter,
                "the GitHub token's login could not be read (set SENTINEL_GITHUB_LOGIN for an app \
                 token): {error}"
            ),
        }
    }
}

impl std::error::Error for Error {}

impl From<std::io::Error> for Error {
    fn from(error: std::io::Error) -> Self {
        Self::Io(error)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Outcome {
    pub findings: usize,
    pub probe_failures: usize,
    pub action_failures: usize,
    pub tally: sentinel::triage::Tally,
}

impl Outcome {
    #[must_use]
    pub const fn clean(&self) -> bool {
        self.probe_failures == 0 && self.action_failures == 0
    }
}

pub struct Clients<'c> {
    pub grafana: &'c crate::sentinel::grafana::Grafana,
    pub github: &'c crate::sentinel::github::GitHub,
    pub login: Option<&'c str>,
}

struct Observed {
    findings: Vec<sentinel::finding::Finding>,
    failures: Vec<(String, String)>,
}

async fn observe(
    config: &sentinel::config::Config,
    grafana: &crate::sentinel::grafana::Grafana,
    now: time::OffsetDateTime,
) -> Observed {
    let mut observed = Observed { findings: Vec::new(), failures: Vec::new() };
    for probe in config.metric_probes() {
        match grafana.prometheus_instant(probe.datasource_uid(), probe.promql().as_str(), now).await
        {
            Ok(samples) => observed.findings.extend(sentinel::detect::metric(probe, &samples)),
            Err(error) => observed.failures.push((probe.name().to_string(), error.to_string())),
        }
    }
    for probe in config.log_probes() {
        match observe_logs(probe, grafana, now).await {
            Ok(found) => observed.findings.extend(found),
            Err(error) => observed.failures.push((probe.name().to_string(), error.to_string())),
        }
    }
    if !config.alert_probes().is_empty() {
        match grafana.alerts().await {
            Ok(alerts) => {
                for probe in config.alert_probes() {
                    observed.findings.extend(sentinel::detect::alerts(probe, &alerts, now));
                }
            },
            Err(error) => {
                for probe in config.alert_probes() {
                    observed.failures.push((probe.name().to_string(), error.to_string()));
                }
            },
        }
    }
    observed
}

async fn observe_logs(
    probe: &sentinel::config::LogProbe,
    grafana: &crate::sentinel::grafana::Grafana,
    now: time::OffsetDateTime,
) -> Result<Vec<sentinel::finding::Finding>, crate::sentinel::grafana::Error> {
    let uid = probe.datasource_uid();
    let current =
        grafana.loki_instant(uid, &sentinel::detect::log_volume_query(probe, false), now).await?;
    let baseline =
        grafana.loki_instant(uid, &sentinel::detect::log_volume_query(probe, true), now).await?;
    let flags = sentinel::detect::log_flags(probe, &current, &baseline);
    let start = now - time::Duration::minutes(i64::from(probe.window_minutes()));
    let mut findings = Vec::with_capacity(flags.len());
    for (index, flag) in flags.iter().enumerate() {
        let lines = if index < SAMPLED_SUBJECTS_MAX {
            let query = sentinel::detect::log_lines_query(probe, flag.label_value());
            grafana.loki_lines(uid, &query, start, now, probe.sample_lines()).await?
        } else {
            Vec::new()
        };
        findings.push(sentinel::detect::log_finding(probe, flag, &lines));
    }
    Ok(findings)
}

pub async fn sweep(
    config: &sentinel::config::Config,
    clients: &Clients<'_>,
    now: time::OffsetDateTime,
    options: Options,
    out: &mut impl std::io::Write,
) -> Result<Outcome, Error> {
    let observed = observe(config, clients.grafana, now).await;
    writeln!(
        out,
        "sentinel: {} probes, {} findings, {} probes failed",
        config.probe_count(),
        observed.findings.len(),
        observed.failures.len()
    )?;
    for (probe, error) in &observed.failures {
        writeln!(out, "  ! probe {probe}: {error}")?;
    }
    let login = match clients.login {
        Some(login) => login.to_owned(),
        None => clients.github.login().await.map_err(Error::Login)?,
    };
    let mut ledger = Vec::new();
    for repo in config.repos() {
        let (entries, skips) = clients.github.ledger(repo, &login).await.map_err(Error::Ledger)?;
        writeln!(
            out,
            "ledger: {repo}: {} sentinel issues by {login} ({} by others and {} unmarked ignored)",
            entries.len(),
            skips.foreign,
            skips.unmarked
        )?;
        ledger.extend(entries);
    }
    let plan = sentinel::triage::plan(&observed.findings, &ledger, config, now);
    let mode = if options.act { "acting" } else { "dry run: pass --act to carry it out" };
    writeln!(
        out,
        "plan ({mode}; {} opened in the last 24 hours of {} allowed):",
        plan.opened_last_day(),
        config.policy().max_opened_per_day()
    )?;
    let mut action_failures = 0_usize;
    for item in plan.items() {
        describe(config, item, now, options, out)?;
        if options.act && item.decision.writes() {
            match carry_out(config, clients.github, item, now).await {
                Ok(url) => writeln!(out, "    -> {url}")?,
                Err(error) => {
                    action_failures += 1;
                    writeln!(out, "    ! {error}")?;
                },
            }
        }
    }
    let tally = plan.tally();
    writeln!(
        out,
        "done: {} to open, {} to comment, {} to reopen, {} kept, {} held{}",
        tally.opened,
        tally.commented,
        tally.reopened,
        tally.kept,
        tally.held,
        if action_failures > 0 { format!(", {action_failures} failed") } else { String::new() }
    )?;
    Ok(Outcome {
        findings: observed.findings.len(),
        probe_failures: observed.failures.len(),
        action_failures,
        tally,
    })
}

fn context<'c>(
    config: &'c sentinel::config::Config,
    route: sentinel::config::ResolvedRoute<'_>,
    now: time::OffsetDateTime,
) -> sentinel::render::Context<'c> {
    sentinel::render::Context {
        grafana_url: config.policy().grafana_url(),
        evidence: route.evidence,
        now,
    }
}

fn describe(
    config: &sentinel::config::Config,
    item: &sentinel::triage::PlanItem<'_>,
    now: time::OffsetDateTime,
    options: Options,
    out: &mut impl std::io::Write,
) -> std::io::Result<()> {
    let finding = item.finding;
    let title = sentinel::render::title(finding);
    let fingerprint = finding.fingerprint();
    let severity = finding.severity();
    match &item.decision {
        sentinel::triage::Decision::Open { route } => {
            writeln!(out, "  open     {} [{severity}] {title} ({fingerprint})", route.repo)?;
            if options.bodies {
                let draft = sentinel::render::issue(finding, *route, context(config, *route, now));
                writeln!(out, "    labels: {}", draft.labels.join(", "))?;
                for line in draft.body.lines() {
                    writeln!(out, "    | {line}")?;
                }
            }
        },
        sentinel::triage::Decision::Comment { entry, .. } => {
            writeln!(out, "  comment  {}#{} [{severity}] {title}", entry.repo(), entry.number())?;
        },
        sentinel::triage::Decision::Reopen { entry, .. } => {
            writeln!(out, "  reopen   {}#{} [{severity}] {title}", entry.repo(), entry.number())?;
        },
        sentinel::triage::Decision::Keep { entry } => {
            writeln!(out, "  keep     {}#{} {title}", entry.repo(), entry.number())?;
        },
        sentinel::triage::Decision::Held(hold) => {
            writeln!(out, "  hold     [{severity}] {title} ({fingerprint}): {hold}")?;
        },
    }
    Ok(())
}

async fn carry_out(
    config: &sentinel::config::Config,
    github: &crate::sentinel::github::GitHub,
    item: &sentinel::triage::PlanItem<'_>,
    now: time::OffsetDateTime,
) -> Result<String, crate::sentinel::github::Error> {
    let finding = item.finding;
    match &item.decision {
        sentinel::triage::Decision::Open { route } => {
            let draft = sentinel::render::issue(finding, *route, context(config, *route, now));
            Ok(github.open(route.repo, &draft).await?.url)
        },
        sentinel::triage::Decision::Comment { entry, route } => {
            let text = sentinel::render::recurrence_comment(finding, context(config, *route, now));
            Ok(github.comment(entry.repo(), entry.number(), &text).await?.url)
        },
        sentinel::triage::Decision::Reopen { entry, route } => {
            github.reopen(entry.repo(), entry.number()).await?;
            let text = sentinel::render::regression_comment(finding, context(config, *route, now));
            Ok(github.comment(entry.repo(), entry.number(), &text).await?.url)
        },
        sentinel::triage::Decision::Keep { entry } => Ok(entry.url().to_owned()),
        sentinel::triage::Decision::Held(_) => Ok(String::new()),
    }
}
