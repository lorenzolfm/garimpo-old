#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
#[serde(tag = "hold", rename_all = "snake_case")]
pub enum Hold {
    Muted { reason: String },
    MutedByHuman { repo: String, number: u64 },
    BelowSeverity,
    SweepBudget,
    DayBudget,
    CommentBudget,
}

impl std::fmt::Display for Hold {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Muted { reason } => write!(formatter, "muted in sentinel.toml: {reason}"),
            Self::MutedByHuman { repo, number } => {
                write!(formatter, "muted: {repo}#{number} was closed as not planned")
            },
            Self::BelowSeverity => formatter.write_str("below min_severity"),
            Self::SweepBudget => formatter.write_str("max_opened_per_sweep reached"),
            Self::DayBudget => formatter.write_str("max_opened_per_day reached"),
            Self::CommentBudget => formatter.write_str("max_comments_per_sweep reached"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Decision<'p> {
    Open { route: crate::config::ResolvedRoute<'p> },
    Comment { entry: &'p crate::ledger::LedgerEntry, route: crate::config::ResolvedRoute<'p> },
    Reopen { entry: &'p crate::ledger::LedgerEntry, route: crate::config::ResolvedRoute<'p> },
    Keep { entry: &'p crate::ledger::LedgerEntry },
    Held(Hold),
}

impl Decision<'_> {
    #[must_use]
    pub const fn verb(&self) -> &'static str {
        match self {
            Self::Open { .. } => "open",
            Self::Comment { .. } => "comment",
            Self::Reopen { .. } => "reopen",
            Self::Keep { .. } => "keep",
            Self::Held(_) => "hold",
        }
    }

    #[must_use]
    pub const fn writes(&self) -> bool {
        matches!(self, Self::Open { .. } | Self::Comment { .. } | Self::Reopen { .. })
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct PlanItem<'p> {
    pub finding: &'p crate::finding::Finding,
    pub decision: Decision<'p>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize)]
pub struct Tally {
    pub opened: u32,
    pub commented: u32,
    pub reopened: u32,
    pub kept: u32,
    pub held: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Plan<'p> {
    items: Vec<PlanItem<'p>>,
    opened_last_day: u32,
}

impl<'p> Plan<'p> {
    #[must_use]
    pub fn items(&self) -> &[PlanItem<'p>] {
        &self.items
    }

    #[must_use]
    pub const fn opened_last_day(&self) -> u32 {
        self.opened_last_day
    }

    #[must_use]
    pub fn tally(&self) -> Tally {
        let mut tally = Tally::default();
        for item in &self.items {
            let counter = match item.decision {
                Decision::Open { .. } => &mut tally.opened,
                Decision::Comment { .. } => &mut tally.commented,
                Decision::Reopen { .. } => &mut tally.reopened,
                Decision::Keep { .. } => &mut tally.kept,
                Decision::Held(_) => &mut tally.held,
            };
            *counter = counter.saturating_add(1);
        }
        tally
    }
}

#[must_use]
pub fn plan<'p>(
    findings: &'p [crate::finding::Finding],
    ledger: &'p [crate::ledger::LedgerEntry],
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
) -> Plan<'p> {
    let policy = config.policy();
    let day_ago = now - time::Duration::DAY;
    let opened_last_day = u32::try_from(
        ledger.iter().filter(|entry| entry.created_at > day_ago && entry.created_at <= now).count(),
    )
    .unwrap_or(u32::MAX);
    let mut order: Vec<&crate::finding::Finding> = findings.iter().collect();
    order.sort_by(|left, right| {
        right.severity.cmp(&left.severity).then_with(|| left.fingerprint.cmp(&right.fingerprint))
    });
    order.dedup_by(|left, right| left.fingerprint == right.fingerprint);
    let mut opened_this_sweep = 0_u32;
    let mut comments_this_sweep = 0_u32;
    let mut items = Vec::with_capacity(order.len());
    for finding in order {
        let decision = decide(
            finding,
            ledger,
            config,
            now,
            &mut opened_this_sweep,
            &mut comments_this_sweep,
            opened_last_day,
        );
        items.push(PlanItem { finding, decision });
    }
    assert!(opened_this_sweep <= policy.max_opened_per_sweep);
    assert!(comments_this_sweep <= policy.max_comments_per_sweep);
    Plan { items, opened_last_day }
}

fn decide<'p>(
    finding: &'p crate::finding::Finding,
    ledger: &'p [crate::ledger::LedgerEntry],
    config: &'p crate::config::Config,
    now: time::OffsetDateTime,
    opened_this_sweep: &mut u32,
    comments_this_sweep: &mut u32,
    opened_last_day: u32,
) -> Decision<'p> {
    let policy = config.policy();
    if let Some(mute) = config.mutes().iter().find(|mute| mute.matches(finding)) {
        return Decision::Held(Hold::Muted { reason: mute.reason().to_owned() });
    }
    if finding.severity < policy.min_severity() {
        return Decision::Held(Hold::BelowSeverity);
    }
    let route = config.route_for(&finding.subject);
    let mut spend_opening = |decision: Decision<'p>| {
        if *opened_this_sweep >= policy.max_opened_per_sweep() {
            return Decision::Held(Hold::SweepBudget);
        }
        if opened_last_day.saturating_add(*opened_this_sweep) >= policy.max_opened_per_day() {
            return Decision::Held(Hold::DayBudget);
        }
        *opened_this_sweep += 1;
        decision
    };
    let Some(entry) = crate::ledger::best(ledger, finding.fingerprint) else {
        return spend_opening(Decision::Open { route });
    };
    match entry.state {
        crate::ledger::IssueState::ClosedNotPlanned => Decision::Held(Hold::MutedByHuman {
            repo: entry.repo.to_string(),
            number: entry.number,
        }),
        crate::ledger::IssueState::ClosedCompleted => {
            spend_opening(Decision::Reopen { entry, route })
        },
        crate::ledger::IssueState::Open => {
            if now - entry.updated_at < policy.recurrence_after() {
                return Decision::Keep { entry };
            }
            if *comments_this_sweep >= policy.max_comments_per_sweep() {
                return Decision::Held(Hold::CommentBudget);
            }
            *comments_this_sweep += 1;
            Decision::Comment { entry, route }
        },
    }
}
