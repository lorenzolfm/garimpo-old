use ctutils::CtEq as _;
use hmac::Mac as _;

pub const WEBHOOK_PAYLOAD_BYTES_MAX: usize = 1_048_576;

const SHA256_BYTES: usize = 32;
const SHA256_HEX_LEN: usize = 64;
const COMMIT_SHA_HEX_LEN: usize = 40;
const DNS_LABEL_MAX_LEN: usize = 63;
const HTTPS_SCHEME: &str = "https://";
const HTTPS_DEFAULT_PORT: &str = "443";
const SIGNATURE_PREFIX: &str = "sha256=";
const HEADS_REF_PREFIX: &str = "refs/heads/";
const TAGS_REF_PREFIX: &str = "refs/tags/";
const ZERO_COMMIT_SHA: &str = "0000000000000000000000000000000000000000";

const _: () = assert!(WEBHOOK_PAYLOAD_BYTES_MAX > 0);
const _: () = assert!(SHA256_BYTES * 2 == SHA256_HEX_LEN);
const _: () = assert!(ZERO_COMMIT_SHA.len() == COMMIT_SHA_HEX_LEN);
const _: () = assert!(HTTPS_SCHEME.len() == 8);
const _: () = assert!(SIGNATURE_PREFIX.len() == 7);

#[must_use]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureCheck {
    Valid,
    EmptySecret,
    MalformedHeader,
    InvalidSignature,
}

impl std::fmt::Display for SignatureCheck {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Valid => formatter.write_str("valid signature"),
            Self::EmptySecret => formatter.write_str("webhook secret must not be empty"),
            Self::MalformedHeader => {
                formatter.write_str("signature header must be sha256=<64 lowercase hex chars>")
            },
            Self::InvalidSignature => formatter.write_str("HMAC-SHA256 signature mismatch"),
        }
    }
}

pub fn verify_github_signature(
    secret: &[u8],
    payload: &[u8],
    signature_header: &str,
) -> SignatureCheck {
    if secret.is_empty() {
        return SignatureCheck::EmptySecret;
    }
    let Some(expected) = decode_sha256_header(signature_header) else {
        return SignatureCheck::MalformedHeader;
    };
    let mut mac = <hmac::Hmac<sha2::Sha256> as hmac::KeyInit>::new_from_slice(secret)
        .unwrap_or_else(|_| unreachable!("HMAC takes a key of any length"));
    mac.update(payload);
    let actual = <[u8; SHA256_BYTES]>::from(mac.finalize().into_bytes());
    if bool::from(actual.ct_eq(&expected)) {
        SignatureCheck::Valid
    } else {
        SignatureCheck::InvalidSignature
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ParsedWebhookEvent {
    Event(WebhookEvent),
    Ignored(IgnoreReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookEvent {
    Push(PushEvent),
    PullRequest(PullRequestEvent),
}

impl WebhookEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        match self {
            Self::Push(push) => push.repo_url(),
            Self::PullRequest(pull_request) => pull_request.repo_url(),
        }
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        match self {
            Self::Push(push) => push.commit_sha(),
            Self::PullRequest(pull_request) => pull_request.commit_sha(),
        }
    }

    #[must_use]
    pub fn target_branch(&self) -> &str {
        match self {
            Self::Push(push) => push.branch(),
            Self::PullRequest(pull_request) => pull_request.base_branch(),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PushEvent {
    repo_url: String,
    branch: String,
    commit_sha: String,
}

impl PushEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub fn branch(&self) -> &str {
        &self.branch
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        &self.commit_sha
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PullRequestAction {
    Opened,
    Synchronize,
    Reopened,
}

impl std::fmt::Display for PullRequestAction {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Opened => formatter.write_str("opened"),
            Self::Synchronize => formatter.write_str("synchronize"),
            Self::Reopened => formatter.write_str("reopened"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PullRequestEvent {
    repo_url: String,
    base_branch: String,
    number: u64,
    commit_sha: String,
    action: PullRequestAction,
}

impl PullRequestEvent {
    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub fn base_branch(&self) -> &str {
        &self.base_branch
    }

    #[must_use]
    pub const fn number(&self) -> u64 {
        self.number
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        &self.commit_sha
    }

    #[must_use]
    pub const fn action(&self) -> PullRequestAction {
        self.action
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IgnoreReason {
    Ping,
    UnsupportedEvent,
    TagPush,
    UnsupportedRef,
    BranchDeleted,
    PullRequestDraft,
    PullRequestActionIgnored,
}

impl std::fmt::Display for IgnoreReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Ping => formatter.write_str("ping event"),
            Self::UnsupportedEvent => formatter.write_str("unsupported GitHub event"),
            Self::TagPush => formatter.write_str("tag push ref"),
            Self::UnsupportedRef => formatter.write_str("non-branch git ref"),
            Self::BranchDeleted => formatter.write_str("branch deletion push"),
            Self::PullRequestDraft => formatter.write_str("draft pull request"),
            Self::PullRequestActionIgnored => formatter.write_str("ignored pull request action"),
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WebhookParseError {
    PayloadTooLarge { bytes: usize, max: usize },
    InvalidEventName,
    InvalidJson { message: String },
    MissingRepositoryUrl,
    InvalidRepositoryUrl { value: String },
    MismatchedRepositoryUrls { html_url: String, clone_url: String },
    InvalidBranch { value: String },
    InvalidCommitSha { value: String },
    MissingPullRequest,
    MissingPullRequestHead,
    MissingPullRequestBase,
    MissingPullRequestNumber,
    InvalidPullRequestNumber { value: u64 },
    MismatchedPullRequestNumber { top_level: u64, nested: u64 },
}

impl std::fmt::Display for WebhookParseError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::PayloadTooLarge { bytes, max } => {
                write!(formatter, "webhook payload is {bytes} bytes, exceeding maximum {max}")
            },
            Self::InvalidEventName => {
                formatter.write_str("X-GitHub-Event header must be a non-empty ASCII token")
            },
            Self::InvalidJson { message } => {
                write!(formatter, "invalid GitHub webhook JSON payload: {message}")
            },
            Self::MissingRepositoryUrl => {
                formatter.write_str("webhook payload is missing repository html_url/clone_url")
            },
            Self::InvalidRepositoryUrl { value } => {
                write!(formatter, "webhook repository URL {value:?} is not a valid https:// repo")
            },
            Self::MismatchedRepositoryUrls { html_url, clone_url } => write!(
                formatter,
                "webhook repository html_url {html_url:?} and clone_url {clone_url:?} disagree",
            ),
            Self::InvalidBranch { value } => {
                write!(formatter, "webhook branch {value:?} is not a valid git branch name")
            },
            Self::InvalidCommitSha { value } => {
                write!(formatter, "webhook commit SHA {value:?} must be 40 lowercase hex chars")
            },
            Self::MissingPullRequest => {
                formatter.write_str("pull_request payload is missing pull_request object")
            },
            Self::MissingPullRequestHead => {
                formatter.write_str("pull_request payload is missing pull_request.head")
            },
            Self::MissingPullRequestBase => {
                formatter.write_str("pull_request payload is missing pull_request.base")
            },
            Self::MissingPullRequestNumber => {
                formatter.write_str("pull_request payload is missing pull request number")
            },
            Self::InvalidPullRequestNumber { value } => {
                write!(formatter, "pull_request number {value} must be at least 1")
            },
            Self::MismatchedPullRequestNumber { top_level, nested } => write!(
                formatter,
                "pull_request top-level number {top_level} does not match nested number {nested}",
            ),
        }
    }
}

impl std::error::Error for WebhookParseError {}

pub fn parse_github_webhook(
    event_name: &str,
    payload: &[u8],
) -> Result<ParsedWebhookEvent, WebhookParseError> {
    if payload.len() > WEBHOOK_PAYLOAD_BYTES_MAX {
        return Err(WebhookParseError::PayloadTooLarge {
            bytes: payload.len(),
            max: WEBHOOK_PAYLOAD_BYTES_MAX,
        });
    }
    if event_name.is_empty()
        || !event_name.bytes().all(|byte| byte.is_ascii_graphic() && !byte.is_ascii_whitespace())
    {
        return Err(WebhookParseError::InvalidEventName);
    }
    match event_name {
        "ping" => Ok(ParsedWebhookEvent::Ignored(IgnoreReason::Ping)),
        "push" => parse_push_payload(payload),
        "pull_request" => parse_pull_request_payload(payload),
        _ => Ok(ParsedWebhookEvent::Ignored(IgnoreReason::UnsupportedEvent)),
    }
}

#[must_use]
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerDecision {
    Trigger { commit_sha: String, ref_name: String, reason: TriggerReason },
    Skip(SkipReason),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TriggerReason {
    Push { branch: String },
    PullRequest { number: u64, base_branch: String, action: PullRequestAction },
}

impl std::fmt::Display for TriggerReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Push { branch } => write!(formatter, "push to {branch}"),
            Self::PullRequest { number, base_branch, action } => {
                write!(formatter, "pull request #{number} ({action}) targeting {base_branch}")
            },
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SkipReason {
    RepositoryMismatch,
    PushTriggersDisabled,
    PullRequestTriggersDisabled,
    BranchNotAllowed,
}

impl std::fmt::Display for SkipReason {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::RepositoryMismatch => formatter.write_str("repository URL mismatch"),
            Self::PushTriggersDisabled => formatter.write_str("push triggers disabled"),
            Self::PullRequestTriggersDisabled => {
                formatter.write_str("pull request triggers disabled")
            },
            Self::BranchNotAllowed => formatter.write_str("branch not in trigger allowlist"),
        }
    }
}

pub fn evaluate_trigger(
    config: &crate::schema::ProjectConfig,
    event: &WebhookEvent,
) -> TriggerDecision {
    let Some(config_repo) = normalize_repo_url(config.project().repo_url()) else {
        return TriggerDecision::Skip(SkipReason::RepositoryMismatch);
    };
    if config_repo != event.repo_url() {
        return TriggerDecision::Skip(SkipReason::RepositoryMismatch);
    }
    match event {
        WebhookEvent::Push(push) => {
            if !config.triggers().on_push() {
                return TriggerDecision::Skip(SkipReason::PushTriggersDisabled);
            }
            if !branch_matches_policy(config, push.branch()) {
                return TriggerDecision::Skip(SkipReason::BranchNotAllowed);
            }
            TriggerDecision::Trigger {
                commit_sha: push.commit_sha.clone(),
                ref_name: format!("{HEADS_REF_PREFIX}{}", push.branch),
                reason: TriggerReason::Push { branch: push.branch.clone() },
            }
        },
        WebhookEvent::PullRequest(pull_request) => {
            if !config.triggers().on_pull_request() {
                return TriggerDecision::Skip(SkipReason::PullRequestTriggersDisabled);
            }
            if !branch_matches_policy(config, pull_request.base_branch()) {
                return TriggerDecision::Skip(SkipReason::BranchNotAllowed);
            }
            TriggerDecision::Trigger {
                commit_sha: pull_request.commit_sha.clone(),
                ref_name: format!("refs/pull/{}/head", pull_request.number),
                reason: TriggerReason::PullRequest {
                    number: pull_request.number,
                    base_branch: pull_request.base_branch.clone(),
                    action: pull_request.action,
                },
            }
        },
    }
}

#[must_use]
pub fn normalize_repo_url(url: &str) -> Option<String> {
    if url.len() > crate::validate::REPO_URL_MAX_LEN || url.len() <= HTTPS_SCHEME.len() {
        return None;
    }
    let scheme_bytes = url.as_bytes().get(..HTTPS_SCHEME.len())?;
    if !scheme_bytes.eq_ignore_ascii_case(HTTPS_SCHEME.as_bytes()) {
        return None;
    }
    let rest = url.get(HTTPS_SCHEME.len()..)?;
    let (authority, raw_path) = rest.split_once('/')?;
    let normalized_authority = normalize_authority(authority)?;
    let normalized_path = normalize_repo_path(raw_path)?;
    let normalized = format!("{HTTPS_SCHEME}{normalized_authority}/{normalized_path}");
    assert!(normalized.starts_with(HTTPS_SCHEME));
    assert!(normalized.len() <= crate::validate::REPO_URL_MAX_LEN);
    Some(normalized)
}

#[derive(serde::Deserialize)]
struct RawRepository {
    html_url: Option<String>,
    clone_url: Option<String>,
}

#[derive(serde::Deserialize)]
struct RawPushPayload {
    #[serde(rename = "ref")]
    git_ref: String,
    after: Option<String>,
    #[serde(default)]
    deleted: bool,
    repository: Option<RawRepository>,
}

#[derive(serde::Deserialize)]
struct RawPullRequestPayload {
    action: String,
    number: Option<u64>,
    pull_request: Option<RawPullRequest>,
    repository: Option<RawRepository>,
}

#[derive(serde::Deserialize)]
struct RawPullRequest {
    number: Option<u64>,
    #[serde(default)]
    draft: bool,
    head: Option<RawPullRequestHead>,
    base: Option<RawPullRequestBase>,
}

#[derive(serde::Deserialize)]
struct RawPullRequestHead {
    sha: String,
}

#[derive(serde::Deserialize)]
struct RawPullRequestBase {
    #[serde(rename = "ref")]
    git_ref: String,
}

fn parse_push_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPushPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    if raw.git_ref.starts_with(TAGS_REF_PREFIX) {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::TagPush));
    }
    let Some(branch) = raw.git_ref.strip_prefix(HEADS_REF_PREFIX) else {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::UnsupportedRef));
    };
    if raw.deleted || raw.after.as_deref() == Some(ZERO_COMMIT_SHA) {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::BranchDeleted));
    }
    if !is_valid_branch(branch) {
        return Err(WebhookParseError::InvalidBranch { value: branch.to_owned() });
    }
    let repo_url = extract_repo_url(raw.repository.as_ref())?;
    let commit_sha = raw.after.unwrap_or_default();
    if !is_valid_commit_sha(&commit_sha) {
        return Err(WebhookParseError::InvalidCommitSha { value: commit_sha });
    }
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_eq!(commit_sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(commit_sha, ZERO_COMMIT_SHA);
    Ok(ParsedWebhookEvent::Event(WebhookEvent::Push(PushEvent {
        repo_url,
        branch: branch.to_owned(),
        commit_sha,
    })))
}

fn parse_pull_request_payload(payload: &[u8]) -> Result<ParsedWebhookEvent, WebhookParseError> {
    assert!(payload.len() <= WEBHOOK_PAYLOAD_BYTES_MAX);
    let raw: RawPullRequestPayload = serde_json::from_slice(payload)
        .map_err(|error| WebhookParseError::InvalidJson { message: error.to_string() })?;
    let action = match raw.action.as_str() {
        "opened" => PullRequestAction::Opened,
        "synchronize" => PullRequestAction::Synchronize,
        "reopened" => PullRequestAction::Reopened,
        _ => return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::PullRequestActionIgnored)),
    };
    let pull_request = raw.pull_request.ok_or(WebhookParseError::MissingPullRequest)?;
    if pull_request.draft {
        return Ok(ParsedWebhookEvent::Ignored(IgnoreReason::PullRequestDraft));
    }
    let number = match (raw.number, pull_request.number) {
        (Some(top_level), Some(nested)) if top_level != nested => {
            return Err(WebhookParseError::MismatchedPullRequestNumber { top_level, nested });
        },
        (Some(value), _) | (_, Some(value)) => {
            if value == 0 {
                return Err(WebhookParseError::InvalidPullRequestNumber { value });
            }
            value
        },
        (None, None) => return Err(WebhookParseError::MissingPullRequestNumber),
    };
    let repo_url = extract_repo_url(raw.repository.as_ref())?;
    let head = pull_request.head.ok_or(WebhookParseError::MissingPullRequestHead)?;
    let base = pull_request.base.ok_or(WebhookParseError::MissingPullRequestBase)?;
    if !is_valid_branch(&base.git_ref) {
        return Err(WebhookParseError::InvalidBranch { value: base.git_ref });
    }
    if !is_valid_commit_sha(&head.sha) {
        return Err(WebhookParseError::InvalidCommitSha { value: head.sha });
    }
    assert!(number >= 1);
    assert!(repo_url.starts_with(HTTPS_SCHEME));
    assert_eq!(head.sha.len(), COMMIT_SHA_HEX_LEN);
    assert_ne!(head.sha, ZERO_COMMIT_SHA);
    Ok(ParsedWebhookEvent::Event(WebhookEvent::PullRequest(PullRequestEvent {
        repo_url,
        base_branch: base.git_ref,
        number,
        commit_sha: head.sha,
        action,
    })))
}

fn extract_repo_url(repository: Option<&RawRepository>) -> Result<String, WebhookParseError> {
    let repo = repository.ok_or(WebhookParseError::MissingRepositoryUrl)?;
    match (repo.html_url.as_deref(), repo.clone_url.as_deref()) {
        (Some(html), Some(clone)) => {
            let normalized_html = normalize_repo_url(html).ok_or_else(|| {
                WebhookParseError::InvalidRepositoryUrl { value: html.to_owned() }
            })?;
            let normalized_clone = normalize_repo_url(clone).ok_or_else(|| {
                WebhookParseError::InvalidRepositoryUrl { value: clone.to_owned() }
            })?;
            if normalized_html != normalized_clone {
                return Err(WebhookParseError::MismatchedRepositoryUrls {
                    html_url: normalized_html,
                    clone_url: normalized_clone,
                });
            }
            Ok(normalized_html)
        },
        (Some(html), None) => normalize_repo_url(html)
            .ok_or_else(|| WebhookParseError::InvalidRepositoryUrl { value: html.to_owned() }),
        (None, Some(clone)) => normalize_repo_url(clone)
            .ok_or_else(|| WebhookParseError::InvalidRepositoryUrl { value: clone.to_owned() }),
        (None, None) => Err(WebhookParseError::MissingRepositoryUrl),
    }
}

fn branch_matches_policy(config: &crate::schema::ProjectConfig, branch: &str) -> bool {
    let allowlist = config.triggers().branches();
    if allowlist.is_empty() {
        branch == config.project().default_branch()
    } else {
        allowlist.iter().any(|allowed| allowed == branch)
    }
}

fn decode_sha256_header(signature_header: &str) -> Option<[u8; SHA256_BYTES]> {
    let hex = signature_header.strip_prefix(SIGNATURE_PREFIX)?;
    let hex_bytes = hex.as_bytes();
    if hex_bytes.len() != SHA256_HEX_LEN {
        return None;
    }
    let (pairs, remainder) = hex_bytes.as_chunks::<2>();
    assert_eq!(remainder, b"");
    let mut decoded = [0_u8; SHA256_BYTES];
    for (slot, pair) in decoded.iter_mut().zip(pairs) {
        let high = decode_lower_hex_nibble(pair[0])?;
        let low = decode_lower_hex_nibble(pair[1])?;
        *slot = (high << 4) | low;
    }
    Some(decoded)
}

const fn decode_lower_hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        _ => None,
    }
}

fn is_valid_commit_sha(value: &str) -> bool {
    value.len() == COMMIT_SHA_HEX_LEN
        && value != ZERO_COMMIT_SHA
        && value.bytes().all(|byte| byte.is_ascii_digit() || matches!(byte, b'a'..=b'f'))
}

fn normalize_authority(authority: &str) -> Option<String> {
    let (host, port) = match authority.split_once(':') {
        Some((left, right)) => (left, Some(right)),
        None => (authority, None),
    };
    if !host.split('.').all(is_valid_host_label) {
        return None;
    }
    if let Some(port_value) = port
        && !is_valid_port(port_value)
    {
        return None;
    }
    let lowered_host = host.to_ascii_lowercase();
    match port {
        None | Some(HTTPS_DEFAULT_PORT) => Some(lowered_host),
        Some(port_value) => Some(format!("{lowered_host}:{port_value}")),
    }
}

fn is_valid_host_label(label: &str) -> bool {
    if label.is_empty() || label.len() > DNS_LABEL_MAX_LEN {
        return false;
    }
    let bytes = label.as_bytes();
    assert_ne!(bytes, b"");
    assert!(bytes.len() <= DNS_LABEL_MAX_LEN);
    if !bytes[0].is_ascii_alphanumeric() || !bytes[bytes.len() - 1].is_ascii_alphanumeric() {
        return false;
    }
    bytes.iter().all(|byte| byte.is_ascii_alphanumeric() || *byte == b'-')
}

fn is_valid_port(port: &str) -> bool {
    if port.starts_with('0') || !port.bytes().all(|byte| byte.is_ascii_digit()) {
        return false;
    }
    port.parse::<u16>().is_ok()
}

fn normalize_repo_path(path: &str) -> Option<&str> {
    if !is_valid_url_path(path) {
        return None;
    }
    let stripped = path.strip_suffix(".git").unwrap_or(path);
    if !is_valid_url_path(stripped) {
        return None;
    }
    Some(stripped)
}

fn is_valid_url_path(path: &str) -> bool {
    if path.is_empty() {
        return false;
    }
    path.split('/').all(|segment| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment.bytes().all(is_valid_url_path_byte)
    })
}

const fn is_valid_url_path_byte(byte: u8) -> bool {
    byte.is_ascii_graphic()
        && !matches!(byte, b'?' | b'#' | b'"' | b'\'' | b'<' | b'>' | b'`' | b'\\')
}

fn is_valid_branch(value: &str) -> bool {
    if value.is_empty() || value.len() > crate::validate::BRANCH_MAX_LEN {
        return false;
    }
    if value.starts_with('-') || value == "@" || value.contains("..") || value.contains("@{") {
        return false;
    }
    if value.chars().any(|ch| {
        ch.is_whitespace()
            || ch.is_control()
            || matches!(ch, '~' | '^' | ':' | '?' | '*' | '[' | '\\')
    }) {
        return false;
    }
    value.split('/').all(|segment| {
        !segment.is_empty()
            && !segment.starts_with('.')
            && !segment.ends_with('.')
            && segment.strip_suffix(".lock").is_none()
    })
}
