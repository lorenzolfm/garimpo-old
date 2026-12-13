pub const LABEL: &str = "sentinel";
pub const MARKER_PREFIX: &str = "<!-- garimpo-sentinel:v1 ";
pub const MARKER_SUFFIX: &str = " -->";
pub const ENTRIES_MAX: usize = 5_000;

const MARKER_MAX_LEN: usize = 128;

const _: () = assert!(
    MARKER_MAX_LEN
        == MARKER_PREFIX.len()
            + "fingerprint=".len()
            + crate::fingerprint::HEX_LEN
            + " probe=".len()
            + crate::config::PROBE_NAME_MAX_LEN
            + MARKER_SUFFIX.len()
);

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub enum IssueState {
    Open,
    ClosedCompleted,
    ClosedNotPlanned,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct LedgerEntry {
    pub(crate) repo: crate::config::Repo,
    pub(crate) number: u64,
    pub(crate) url: String,
    pub(crate) fingerprint: crate::fingerprint::Fingerprint,
    pub(crate) probe: crate::config::ProbeName,
    pub(crate) state: IssueState,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) created_at: time::OffsetDateTime,
    #[serde(with = "time::serde::rfc3339")]
    pub(crate) updated_at: time::OffsetDateTime,
}

impl LedgerEntry {
    #[must_use]
    pub const fn repo(&self) -> &crate::config::Repo {
        &self.repo
    }

    #[must_use]
    pub const fn number(&self) -> u64 {
        self.number
    }

    #[must_use]
    pub fn url(&self) -> &str {
        &self.url
    }

    #[must_use]
    pub const fn fingerprint(&self) -> crate::fingerprint::Fingerprint {
        self.fingerprint
    }

    #[must_use]
    pub const fn probe(&self) -> &crate::config::ProbeName {
        &self.probe
    }

    #[must_use]
    pub const fn state(&self) -> IssueState {
        self.state
    }

    #[must_use]
    pub const fn created_at(&self) -> time::OffsetDateTime {
        self.created_at
    }

    #[must_use]
    pub const fn updated_at(&self) -> time::OffsetDateTime {
        self.updated_at
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct IssueSnapshot<'i> {
    pub repo: &'i crate::config::Repo,
    pub number: u64,
    pub url: &'i str,
    pub author: &'i str,
    pub body: &'i str,
    pub has_label: bool,
    pub is_pull_request: bool,
    pub state: &'i str,
    pub state_reason: Option<&'i str>,
    pub created_at: time::OffsetDateTime,
    pub updated_at: time::OffsetDateTime,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Skipped {
    PullRequest,
    NoLabel,
    OtherAuthor,
    NoMarker,
    UnknownState,
}

pub fn entry(issue: &IssueSnapshot<'_>, own_login: &str) -> Result<LedgerEntry, Skipped> {
    if issue.is_pull_request {
        return Err(Skipped::PullRequest);
    }
    if !issue.has_label {
        return Err(Skipped::NoLabel);
    }
    if !issue.author.eq_ignore_ascii_case(own_login) {
        return Err(Skipped::OtherAuthor);
    }
    let Some((fingerprint, probe)) = parse_marker(issue.body) else {
        return Err(Skipped::NoMarker);
    };
    let state = match (issue.state, issue.state_reason) {
        ("open", _) => IssueState::Open,
        ("closed", Some("not_planned" | "duplicate")) => IssueState::ClosedNotPlanned,
        ("closed", _) => IssueState::ClosedCompleted,
        _ => return Err(Skipped::UnknownState),
    };
    Ok(LedgerEntry {
        repo: issue.repo.clone(),
        number: issue.number,
        url: issue.url.to_owned(),
        fingerprint,
        probe,
        state,
        created_at: issue.created_at,
        updated_at: issue.updated_at,
    })
}

#[must_use]
pub fn marker(
    fingerprint: crate::fingerprint::Fingerprint,
    probe: &crate::config::ProbeName,
) -> String {
    let marker = format!("{MARKER_PREFIX}fingerprint={fingerprint} probe={probe}{MARKER_SUFFIX}");
    assert!(marker.len() <= MARKER_MAX_LEN);
    marker
}

#[must_use]
pub fn parse_marker(
    body: &str,
) -> Option<(crate::fingerprint::Fingerprint, crate::config::ProbeName)> {
    let line = body.lines().rev().map(str::trim).find(|line| !line.is_empty())?;
    if line.len() > MARKER_MAX_LEN {
        return None;
    }
    let inner = line.strip_prefix(MARKER_PREFIX)?.strip_suffix(MARKER_SUFFIX)?;
    let mut fields = inner.split(' ');
    let fingerprint = fields.next()?.strip_prefix("fingerprint=")?;
    let probe = fields.next()?.strip_prefix("probe=")?;
    if fields.next().is_some() {
        return None;
    }
    let fingerprint = crate::fingerprint::Fingerprint::parse(fingerprint).ok()?;
    let probe = crate::config::ProbeName::parse(probe).ok()?;
    Some((fingerprint, probe))
}

#[must_use]
pub fn best(
    ledger: &[LedgerEntry],
    fingerprint: crate::fingerprint::Fingerprint,
) -> Option<&LedgerEntry> {
    ledger.iter().filter(|entry| entry.fingerprint == fingerprint).max_by(|left, right| {
        let open = |entry: &LedgerEntry| entry.state == IssueState::Open;
        open(left)
            .cmp(&open(right))
            .then_with(|| left.created_at.cmp(&right.created_at))
            .then_with(|| left.number.cmp(&right.number))
    })
}
