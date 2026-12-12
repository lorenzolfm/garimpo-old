pub const CRASH_HASH_MIN_HEX_LEN: usize = 8;
pub const CRASH_HASH_MAX_HEX_LEN: usize = crate::layout::SHA256_HEX_LEN;
pub const ERROR_LINES_MAX: usize = 128;
pub const ARTIFACT_PATHS_MAX: usize = 256;
pub const STAT_LINE_TOKENS_MAX: usize = 64;

const _: () = assert!(CRASH_HASH_MIN_HEX_LEN <= CRASH_HASH_MAX_HEX_LEN);
const _: () = assert!(CRASH_HASH_MAX_HEX_LEN == crate::layout::SHA256_HEX_LEN);
const _: () = assert!(ERROR_LINES_MAX > 0);
const _: () = assert!(ARTIFACT_PATHS_MAX > 0);
const _: () = assert!(STAT_LINE_TOKENS_MAX >= 16);

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CrashKind {
    Panic,
    Asan,
    Oom,
    Timeout,
    Leak,
    SlowUnit,
    Crash,
}

impl CrashKind {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Panic => "panic",
            Self::Asan => "asan",
            Self::Oom => "oom",
            Self::Timeout => "timeout",
            Self::Leak => "leak",
            Self::SlowUnit => "slow_unit",
            Self::Crash => "crash",
        }
    }

    pub fn parse(value: &str) -> Result<Self, CrashNameError> {
        if value.eq_ignore_ascii_case("panic") {
            return Ok(Self::Panic);
        }
        if value.eq_ignore_ascii_case("asan") {
            return Ok(Self::Asan);
        }
        if value.eq_ignore_ascii_case("oom") || value.eq_ignore_ascii_case("out-of-memory") {
            return Ok(Self::Oom);
        }
        if value.eq_ignore_ascii_case("timeout") {
            return Ok(Self::Timeout);
        }
        if value.eq_ignore_ascii_case("leak") {
            return Ok(Self::Leak);
        }
        if value.eq_ignore_ascii_case("slow_unit") || value.eq_ignore_ascii_case("slow-unit") {
            return Ok(Self::SlowUnit);
        }
        if value.eq_ignore_ascii_case("crash") || value.eq_ignore_ascii_case("deadly-signal") {
            return Ok(Self::Crash);
        }
        Err(CrashNameError::UnknownKind(value.to_owned()))
    }

    const fn priority(self) -> u8 {
        match self {
            Self::Panic => 7,
            Self::Asan => 6,
            Self::Oom => 5,
            Self::Timeout => 4,
            Self::Leak => 3,
            Self::Crash => 2,
            Self::SlowUnit => 1,
        }
    }
}

impl std::fmt::Display for CrashKind {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CrashNameError {
    InvalidFormat,
    TooLong { len: usize, max: usize },
    InvalidTarget,
    InvalidCommit,
    UnknownKind(String),
    InvalidHash,
}

impl std::fmt::Display for CrashNameError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidFormat => {
                formatter.write_str("crash name must match <target>-<commit>-<kind>-<hash>")
            },
            Self::TooLong { len, max } => {
                write!(formatter, "crash name length {len} exceeds maximum of {max} bytes")
            },
            Self::InvalidTarget => formatter.write_str("invalid target name in crash artifact"),
            Self::InvalidCommit => formatter.write_str("invalid commit hash in crash artifact"),
            Self::UnknownKind(kind) => write!(formatter, "unknown crash kind '{kind}'"),
            Self::InvalidHash => formatter.write_str("invalid artifact hash in crash artifact"),
        }
    }
}

impl std::error::Error for CrashNameError {}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize)]
pub struct CrashArtifactName {
    target: String,
    commit: String,
    kind: CrashKind,
    hash: String,
}

impl CrashArtifactName {
    pub fn new(
        target: &str,
        commit: &str,
        kind: CrashKind,
        hash: &str,
    ) -> Result<Self, CrashNameError> {
        if crate::layout::validate_component(target, "target").is_err() || target.ends_with('-') {
            return Err(CrashNameError::InvalidTarget);
        }
        if crate::layout::validate_hex(
            commit,
            "commit",
            crate::layout::COMMIT_MIN_HEX_LEN,
            crate::layout::COMMIT_MAX_HEX_LEN,
        )
        .is_err()
        {
            return Err(CrashNameError::InvalidCommit);
        }
        if crate::layout::validate_hex(hash, "hash", CRASH_HASH_MIN_HEX_LEN, CRASH_HASH_MAX_HEX_LEN)
            .is_err()
        {
            return Err(CrashNameError::InvalidHash);
        }

        let formatted_len = target
            .len()
            .saturating_add(1)
            .saturating_add(commit.len())
            .saturating_add(1)
            .saturating_add(kind.as_str().len())
            .saturating_add(1)
            .saturating_add(hash.len());
        if formatted_len > crate::layout::SEGMENT_BYTES_MAX {
            return Err(CrashNameError::TooLong {
                len: formatted_len,
                max: crate::layout::SEGMENT_BYTES_MAX,
            });
        }

        Ok(Self {
            target: target.to_owned(),
            commit: commit.to_ascii_lowercase(),
            kind,
            hash: hash.to_ascii_lowercase(),
        })
    }

    pub fn parse(name: &str) -> Result<Self, CrashNameError> {
        if name.len() > crate::layout::SEGMENT_BYTES_MAX {
            return Err(CrashNameError::TooLong {
                len: name.len(),
                max: crate::layout::SEGMENT_BYTES_MAX,
            });
        }
        if name.is_empty()
            || name.contains('/')
            || name.contains('\\')
            || name.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
        {
            return Err(CrashNameError::InvalidFormat);
        }

        let (before_hash, hash) = name.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;
        if crate::layout::validate_hex(hash, "hash", CRASH_HASH_MIN_HEX_LEN, CRASH_HASH_MAX_HEX_LEN)
            .is_err()
        {
            return Err(CrashNameError::InvalidHash);
        }

        let (before_kind, kind) = split_crash_kind(before_hash)?;
        let (target, commit) = before_kind.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;

        Self::new(target, commit, kind, hash)
    }

    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    #[must_use]
    pub fn commit(&self) -> &str {
        &self.commit
    }

    #[must_use]
    pub const fn kind(&self) -> CrashKind {
        self.kind
    }

    #[must_use]
    pub fn hash(&self) -> &str {
        &self.hash
    }

    #[must_use]
    pub fn format_file_name(&self) -> String {
        let formatted =
            format!("{}-{}-{}-{}", self.target, self.commit, self.kind.as_str(), self.hash);
        assert!(formatted.len() <= crate::layout::SEGMENT_BYTES_MAX);
        formatted
    }
}

impl<'de> serde::Deserialize<'de> for CrashArtifactName {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        struct RawCrashArtifactName {
            target: String,
            commit: String,
            kind: CrashKind,
            hash: String,
        }

        let raw = <RawCrashArtifactName as serde::Deserialize>::deserialize(deserializer)?;
        Self::new(&raw.target, &raw.commit, raw.kind, &raw.hash).map_err(serde::de::Error::custom)
    }
}

pub fn parse_crash_name(name: &str) -> Result<CrashArtifactName, CrashNameError> {
    CrashArtifactName::parse(name)
}

fn split_crash_kind(before_hash: &str) -> Result<(&str, CrashKind), CrashNameError> {
    const HYPHENATED_KINDS: [(&str, CrashKind); 3] = [
        ("-slow-unit", CrashKind::SlowUnit),
        ("-out-of-memory", CrashKind::Oom),
        ("-deadly-signal", CrashKind::Crash),
    ];

    for (suffix, kind) in HYPHENATED_KINDS {
        if let Some(prefix_len) = before_hash.len().checked_sub(suffix.len())
            && before_hash.is_char_boundary(prefix_len)
            && before_hash[prefix_len..].eq_ignore_ascii_case(suffix)
        {
            return Ok((&before_hash[..prefix_len], kind));
        }
    }

    let (before_kind, kind_str) =
        before_hash.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;
    let kind = CrashKind::parse(kind_str)?;
    Ok((before_kind, kind))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibFuzzerStats {
    pub executions: u64,
    pub coverage_edges: u64,
    pub features: u64,
    pub corpus_count: u64,
    pub corpus_bytes: u64,
    pub execs_per_sec: u64,
    pub rss_mb: u64,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct LibFuzzerReport {
    pub stats: Option<LibFuzzerStats>,
    pub completed: bool,
    pub crash_kind: Option<CrashKind>,
    pub error_summary: Option<String>,
    pub error_lines: Vec<String>,
    pub artifact_paths: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ErrorLineRole {
    Panic,
    ErrorHeader,
    Summary,
    Detail,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum StatKey {
    Cov,
    Ft,
    Corp,
    ExecsPerSec,
    Rss,
}

#[must_use]
pub fn parse_stat_line(line: &str) -> Option<LibFuzzerStats> {
    parse_stat_line_with_event(line).map(|(stats, _)| stats)
}

fn parse_stat_line_with_event(line: &str) -> Option<(LibFuzzerStats, bool)> {
    let mut tokens = line.split_whitespace();
    let first = tokens.next()?;
    let executions = parse_ascii_u64(first.strip_prefix('#')?)?;
    let event = tokens.next()?;
    let is_done = event == "DONE";

    let mut coverage_edges = None;
    let mut features = None;
    let mut corpus = None;
    let mut execs_per_sec = None;
    let mut rss_mb = None;
    let mut seen_tokens: usize = 0;
    let mut pending_key: Option<StatKey> = None;

    for token in tokens {
        seen_tokens += 1;
        if seen_tokens > STAT_LINE_TOKENS_MAX {
            return None;
        }
        if let Some(key) = pending_key.take() {
            match key {
                StatKey::Cov => coverage_edges = parse_ascii_u64(token),
                StatKey::Ft => features = parse_ascii_u64(token),
                StatKey::Corp => corpus = parse_corpus_pair(token),
                StatKey::ExecsPerSec => execs_per_sec = parse_ascii_u64(token),
                StatKey::Rss => rss_mb = parse_rss_mb(token),
            }
            continue;
        }
        pending_key = match token {
            "cov:" => {
                coverage_edges = None;
                Some(StatKey::Cov)
            },
            "ft:" => {
                features = None;
                Some(StatKey::Ft)
            },
            "corp:" => {
                corpus = None;
                Some(StatKey::Corp)
            },
            "exec/s:" => {
                execs_per_sec = None;
                Some(StatKey::ExecsPerSec)
            },
            "rss:" => {
                rss_mb = None;
                Some(StatKey::Rss)
            },
            _ => None,
        };
    }

    let (corpus_count, corpus_bytes) = corpus?;
    Some((
        LibFuzzerStats {
            executions,
            coverage_edges: coverage_edges?,
            features: features?,
            corpus_count,
            corpus_bytes,
            execs_per_sec: execs_per_sec?,
            rss_mb: rss_mb?,
        },
        is_done,
    ))
}

fn parse_ascii_u64(value: &str) -> Option<u64> {
    if value.is_empty() || !value.bytes().all(|byte| byte.is_ascii_digit()) {
        return None;
    }
    value.parse::<u64>().ok()
}

fn split_number_and_unit(value: &str) -> (&str, &str) {
    let split = value.bytes().position(|byte| !byte.is_ascii_digit()).unwrap_or(value.len());
    value.split_at(split)
}

fn parse_corpus_pair(value: &str) -> Option<(u64, u64)> {
    let (count_str, size_str) = value.split_once('/')?;
    let count = parse_ascii_u64(count_str)?;
    let bytes = parse_byte_size(size_str)?;
    Some((count, bytes))
}

fn parse_byte_size(value: &str) -> Option<u64> {
    let (digits, unit) = split_number_and_unit(value);
    let number = parse_ascii_u64(digits)?;
    if unit.eq_ignore_ascii_case("gb") {
        return number.checked_mul(1024 * 1024 * 1024);
    }
    if unit.eq_ignore_ascii_case("mb") {
        return number.checked_mul(1024 * 1024);
    }
    if unit.eq_ignore_ascii_case("kb") {
        return number.checked_mul(1024);
    }
    if unit.is_empty() || unit.eq_ignore_ascii_case("b") {
        return Some(number);
    }
    None
}

fn parse_rss_mb(value: &str) -> Option<u64> {
    let (digits, unit) = split_number_and_unit(value);
    let number = parse_ascii_u64(digits)?;
    if unit.is_empty() || unit.eq_ignore_ascii_case("mb") {
        return Some(number);
    }
    if unit.eq_ignore_ascii_case("gb") {
        return number.checked_mul(1024);
    }
    if unit.eq_ignore_ascii_case("kb") {
        return Some(floor_div_u64(number, 1024));
    }
    if unit.eq_ignore_ascii_case("b") {
        return Some(floor_div_u64(number, 1024 * 1024));
    }
    None
}

fn floor_div_u64(dividend: u64, divisor: u64) -> u64 {
    assert!(divisor > 0);
    dividend / divisor
}

#[must_use]
pub fn parse_log(log: &str) -> LibFuzzerReport {
    let mut lines = log.lines().peekable();
    let mut stats = None;
    let mut completed = false;
    let mut crash_kind: Option<CrashKind> = None;
    let mut inferred_artifact_kind: Option<CrashKind> = None;
    let mut panic_summary: Option<String> = None;
    let mut primary_error: Option<(CrashKind, String)> = None;
    let mut summary_line: Option<(CrashKind, String)> = None;
    let mut error_lines = Vec::new();
    let mut artifact_paths = Vec::new();

    while let Some(raw_line) = lines.next() {
        let trimmed = raw_line.trim();
        if let Some((parsed, is_done)) = parse_stat_line_with_event(trimmed) {
            stats = Some(parsed);
            if is_done {
                completed = true;
            }
        }

        if let Some((_, path)) = trimmed.split_once("Test unit written to ") {
            let candidate = path.trim();
            if !candidate.is_empty() {
                if let Some(inferred) = infer_kind_from_artifact_path(candidate) {
                    update_crash_kind(&mut inferred_artifact_kind, inferred);
                }
                if artifact_paths.len() < ARTIFACT_PATHS_MAX {
                    artifact_paths.push(candidate.to_owned());
                }
            }
        }

        if let Some((kind, role)) = classify_error_line(trimmed) {
            update_crash_kind(&mut crash_kind, kind);
            push_bounded(&mut error_lines, trimmed.to_owned(), ERROR_LINES_MAX);

            match role {
                ErrorLineRole::Panic => {
                    let mut combined = trimmed.to_owned();
                    if trimmed.ends_with(':')
                        && let Some(&next_line) = lines.peek()
                    {
                        let next_trimmed = next_line.trim();
                        if is_panic_message_continuation(next_trimmed) {
                            let consumed = lines.next();
                            assert!(consumed.is_some());
                            push_bounded(
                                &mut error_lines,
                                next_trimmed.to_owned(),
                                ERROR_LINES_MAX,
                            );
                            combined.push(' ');
                            combined.push_str(next_trimmed);
                        }
                    }
                    if panic_summary.is_none() {
                        panic_summary = Some(combined);
                    }
                },
                ErrorLineRole::ErrorHeader => {
                    update_prioritized_line(&mut primary_error, kind, trimmed);
                },
                ErrorLineRole::Summary => {
                    update_prioritized_line(&mut summary_line, kind, trimmed);
                },
                ErrorLineRole::Detail => {},
            }
        }
    }

    if crash_kind.is_none() {
        crash_kind = inferred_artifact_kind;
    }

    let error_summary = panic_summary
        .or_else(|| primary_error.map(|(_, line)| line))
        .or_else(|| summary_line.map(|(_, line)| line))
        .or_else(|| error_lines.first().cloned());

    assert!(error_lines.len() <= ERROR_LINES_MAX);
    assert!(artifact_paths.len() <= ARTIFACT_PATHS_MAX);
    if error_summary.is_some() {
        assert!(crash_kind.is_some());
    }

    LibFuzzerReport { stats, completed, crash_kind, error_summary, error_lines, artifact_paths }
}

fn push_bounded(target: &mut Vec<String>, value: String, max_len: usize) {
    if target.len() < max_len {
        target.push(value);
    }
}

fn is_panic_message_continuation(line: &str) -> bool {
    !line.is_empty()
        && !line.starts_with("note:")
        && !line.starts_with("stack backtrace:")
        && !line.starts_with("==")
        && !line.contains("Test unit written to ")
        && classify_error_line(line).is_none()
        && parse_stat_line_with_event(line).is_none()
}

fn update_crash_kind(current: &mut Option<CrashKind>, candidate: CrashKind) {
    match *current {
        Some(existing) if existing.priority() >= candidate.priority() => {},
        _ => *current = Some(candidate),
    }
}

fn update_prioritized_line(current: &mut Option<(CrashKind, String)>, kind: CrashKind, line: &str) {
    match current {
        Some((existing_kind, _)) if existing_kind.priority() >= kind.priority() => {},
        _ => *current = Some((kind, line.to_owned())),
    }
}

fn classify_error_line(line: &str) -> Option<(CrashKind, ErrorLineRole)> {
    if line.contains("panicked at ") {
        return Some((CrashKind::Panic, ErrorLineRole::Panic));
    }
    if line.contains("ERROR: AddressSanitizer:") {
        return Some((CrashKind::Asan, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: AddressSanitizer:") {
        return Some((CrashKind::Asan, ErrorLineRole::Summary));
    }
    if line.contains("ERROR: LeakSanitizer:") {
        return Some((CrashKind::Leak, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: LeakSanitizer:") {
        return Some((CrashKind::Leak, ErrorLineRole::Summary));
    }
    if line.contains("ERROR: libFuzzer: out-of-memory") {
        return Some((CrashKind::Oom, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: libFuzzer: out-of-memory") {
        return Some((CrashKind::Oom, ErrorLineRole::Summary));
    }
    if line.contains("ERROR: libFuzzer: timeout") {
        return Some((CrashKind::Timeout, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: libFuzzer: timeout") {
        return Some((CrashKind::Timeout, ErrorLineRole::Summary));
    }
    if line.starts_with("ALARM: working on the last Unit") {
        return Some((CrashKind::Timeout, ErrorLineRole::Detail));
    }
    if line.contains("ERROR: libFuzzer: deadly signal")
        || line.contains("ERROR: libFuzzer: fuzz target exited")
    {
        return Some((CrashKind::Crash, ErrorLineRole::ErrorHeader));
    }
    if line.contains("SUMMARY: libFuzzer:") {
        return Some((CrashKind::Crash, ErrorLineRole::Summary));
    }
    if line.contains("runtime error:") {
        return Some((CrashKind::Asan, ErrorLineRole::ErrorHeader));
    }
    None
}

fn infer_kind_from_artifact_path(path: &str) -> Option<CrashKind> {
    let file_name = match path.rsplit_once(['/', '\\']) {
        Some((_, name)) => name,
        None => path,
    };
    if file_name.starts_with("oom-") {
        return Some(CrashKind::Oom);
    }
    if file_name.starts_with("timeout-") {
        return Some(CrashKind::Timeout);
    }
    if file_name.starts_with("leak-") {
        return Some(CrashKind::Leak);
    }
    if file_name.starts_with("slow-unit-") {
        return Some(CrashKind::SlowUnit);
    }
    if file_name.starts_with("crash-") {
        return Some(CrashKind::Crash);
    }
    None
}
