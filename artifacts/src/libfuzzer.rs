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
        match value.to_ascii_lowercase().as_str() {
            "panic" => Ok(Self::Panic),
            "asan" => Ok(Self::Asan),
            "oom" | "out-of-memory" => Ok(Self::Oom),
            "timeout" => Ok(Self::Timeout),
            "leak" => Ok(Self::Leak),
            "slow_unit" | "slow-unit" => Ok(Self::SlowUnit),
            "crash" | "deadly-signal" => Ok(Self::Crash),
            _ => Err(CrashNameError::UnknownKind(value.to_owned())),
        }
    }

    const fn priority(self) -> u8 {
        match self {
            Self::Panic => 6,
            Self::Asan => 5,
            Self::Oom => 4,
            Self::Timeout => 3,
            Self::Leak => 2,
            Self::SlowUnit | Self::Crash => 1,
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
            Self::InvalidTarget => formatter.write_str("invalid target name in crash artifact"),
            Self::InvalidCommit => formatter.write_str("invalid commit hash in crash artifact"),
            Self::UnknownKind(kind) => write!(formatter, "unknown crash kind '{kind}'"),
            Self::InvalidHash => formatter.write_str("invalid artifact hash in crash artifact"),
        }
    }
}

impl std::error::Error for CrashNameError {}

#[derive(Debug, Clone, PartialEq, Eq, Hash, serde::Serialize, serde::Deserialize)]
pub struct CrashArtifactName {
    pub target: String,
    pub commit: String,
    pub kind: CrashKind,
    pub hash: String,
}

impl CrashArtifactName {
    #[must_use]
    pub fn format_file_name(&self) -> String {
        format!("{}-{}-{}-{}", self.target, self.commit, self.kind.as_str(), self.hash)
    }
}

pub fn parse_crash_name(name: &str) -> Result<CrashArtifactName, CrashNameError> {
    if name.is_empty()
        || name.contains('/')
        || name.contains('\\')
        || name.bytes().any(|byte| byte < 0x20 || byte == 0x7f)
    {
        return Err(CrashNameError::InvalidFormat);
    }

    let (before_hash, hash) = name.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;
    if hash.len() < 8 || hash.len() > 64 || !hash.bytes().all(|byte| byte.is_ascii_hexdigit()) {
        return Err(CrashNameError::InvalidHash);
    }

    let (before_kind, kind) = split_crash_kind(before_hash)?;
    let (target, commit) = before_kind.rsplit_once('-').ok_or(CrashNameError::InvalidFormat)?;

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

    if crate::layout::validate_component(target, "target").is_err() || target.ends_with('-') {
        return Err(CrashNameError::InvalidTarget);
    }

    Ok(CrashArtifactName {
        target: target.to_owned(),
        commit: commit.to_ascii_lowercase(),
        kind,
        hash: hash.to_ascii_lowercase(),
    })
}

fn split_crash_kind(before_hash: &str) -> Result<(&str, CrashKind), CrashNameError> {
    const HYPHENATED_KINDS: [(&str, CrashKind); 3] = [
        ("-slow-unit", CrashKind::SlowUnit),
        ("-out-of-memory", CrashKind::Oom),
        ("-deadly-signal", CrashKind::Crash),
    ];

    let lower = before_hash.to_ascii_lowercase();
    for (suffix, kind) in HYPHENATED_KINDS {
        if lower.ends_with(suffix) {
            let prefix_len = before_hash.len() - suffix.len();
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

#[must_use]
pub fn parse_stat_line(line: &str) -> Option<LibFuzzerStats> {
    parse_stat_line_with_event(line).map(|(stats, _)| stats)
}

fn parse_stat_line_with_event(line: &str) -> Option<(LibFuzzerStats, bool)> {
    let mut tokens = line.split_whitespace();
    let first = tokens.next()?;
    let executions = first.strip_prefix('#')?.parse::<u64>().ok()?;
    let event = tokens.next()?;
    let is_done = event == "DONE";

    let mut coverage_edges = None;
    let mut features = None;
    let mut corpus = None;
    let mut execs_per_sec = None;
    let mut rss_mb = None;

    while let Some(token) = tokens.next() {
        match token {
            "cov:" => {
                coverage_edges = tokens.next().and_then(|value| value.parse::<u64>().ok());
            },
            "ft:" => {
                features = tokens.next().and_then(|value| value.parse::<u64>().ok());
            },
            "corp:" => {
                corpus = tokens.next().and_then(parse_corpus_pair);
            },
            "exec/s:" => {
                execs_per_sec = tokens.next().and_then(|value| value.parse::<u64>().ok());
            },
            "rss:" => {
                rss_mb = tokens.next().and_then(parse_rss_mb);
            },
            _ => {},
        }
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

fn parse_corpus_pair(value: &str) -> Option<(u64, u64)> {
    let (count_str, size_str) = value.split_once('/')?;
    let count = count_str.parse::<u64>().ok()?;
    let bytes = parse_byte_size(size_str)?;
    Some((count, bytes))
}

fn parse_byte_size(value: &str) -> Option<u64> {
    let lower = value.to_ascii_lowercase();
    if let Some(number) = lower.strip_suffix("gb") {
        return number.parse::<u64>().ok()?.checked_mul(1024 * 1024 * 1024);
    }
    if let Some(number) = lower.strip_suffix("mb") {
        return number.parse::<u64>().ok()?.checked_mul(1024 * 1024);
    }
    if let Some(number) = lower.strip_suffix("kb") {
        return number.parse::<u64>().ok()?.checked_mul(1024);
    }
    if let Some(number) = lower.strip_suffix('b') {
        return number.parse::<u64>().ok();
    }
    lower.parse::<u64>().ok()
}

fn parse_rss_mb(value: &str) -> Option<u64> {
    let lower = value.to_ascii_lowercase();
    if let Some(number) = lower.strip_suffix("mb") {
        return number.parse::<u64>().ok();
    }
    if let Some(number) = lower.strip_suffix("gb") {
        return number.parse::<u64>().ok()?.checked_mul(1024);
    }
    if let Some(number) = lower.strip_suffix("kb") {
        return Some(number.parse::<u64>().ok()? / 1024);
    }
    if let Some(number) = lower.strip_suffix('b') {
        return Some(number.parse::<u64>().ok()? / (1024 * 1024));
    }
    lower.parse::<u64>().ok()
}

#[must_use]
pub fn parse_log(log: &str) -> LibFuzzerReport {
    let lines: Vec<&str> = log.lines().collect();
    let mut stats = None;
    let mut completed = false;
    let mut crash_kind: Option<CrashKind> = None;
    let mut panic_summary: Option<String> = None;
    let mut primary_error: Option<String> = None;
    let mut summary_line: Option<String> = None;
    let mut error_lines = Vec::new();
    let mut artifact_paths = Vec::new();

    let mut index = 0;
    while index < lines.len() {
        let trimmed = lines[index].trim();
        if let Some((parsed, is_done)) = parse_stat_line_with_event(trimmed) {
            stats = Some(parsed);
            if is_done {
                completed = true;
            }
        }

        if let Some((_, path)) = trimmed.split_once("Test unit written to ") {
            let candidate = path.trim();
            if !candidate.is_empty() {
                artifact_paths.push(candidate.to_owned());
            }
        }

        if let Some((kind, is_panic, is_error_header, is_summary)) = classify_error_line(trimmed) {
            update_crash_kind(&mut crash_kind, kind);
            error_lines.push(trimmed.to_owned());

            if is_panic {
                let mut combined = trimmed.to_owned();
                if trimmed.ends_with(':')
                    && let Some(next_line) = lines.get(index + 1)
                {
                    let next_trimmed = next_line.trim();
                    if !next_trimmed.is_empty()
                        && !next_trimmed.starts_with("note:")
                        && !next_trimmed.starts_with("stack backtrace:")
                        && !next_trimmed.starts_with("==")
                    {
                        error_lines.push(next_trimmed.to_owned());
                        combined.push(' ');
                        combined.push_str(next_trimmed);
                        index += 1;
                    }
                }
                if panic_summary.is_none() {
                    panic_summary = Some(combined);
                }
            } else if is_error_header && primary_error.is_none() {
                primary_error = Some(trimmed.to_owned());
            } else if is_summary && summary_line.is_none() {
                summary_line = Some(trimmed.to_owned());
            }
        }

        index += 1;
    }

    if crash_kind.is_none() {
        for path in &artifact_paths {
            if let Some(inferred) = infer_kind_from_artifact_path(path) {
                update_crash_kind(&mut crash_kind, inferred);
            }
        }
    }

    let error_summary =
        panic_summary.or(primary_error).or(summary_line).or_else(|| error_lines.first().cloned());

    LibFuzzerReport { stats, completed, crash_kind, error_summary, error_lines, artifact_paths }
}

fn update_crash_kind(current: &mut Option<CrashKind>, candidate: CrashKind) {
    match *current {
        Some(existing) if existing.priority() >= candidate.priority() => {},
        _ => *current = Some(candidate),
    }
}

fn classify_error_line(line: &str) -> Option<(CrashKind, bool, bool, bool)> {
    if line.contains("panicked at ") {
        return Some((CrashKind::Panic, true, false, false));
    }
    if line.contains("ERROR: AddressSanitizer:") {
        return Some((CrashKind::Asan, false, true, false));
    }
    if line.contains("SUMMARY: AddressSanitizer:") {
        return Some((CrashKind::Asan, false, false, true));
    }
    if line.contains("ERROR: LeakSanitizer:") {
        return Some((CrashKind::Leak, false, true, false));
    }
    if line.contains("SUMMARY: LeakSanitizer:") {
        return Some((CrashKind::Leak, false, false, true));
    }
    if line.contains("ERROR: libFuzzer: out-of-memory") {
        return Some((CrashKind::Oom, false, true, false));
    }
    if line.contains("SUMMARY: libFuzzer: out-of-memory") {
        return Some((CrashKind::Oom, false, false, true));
    }
    if line.contains("ERROR: libFuzzer: timeout") {
        return Some((CrashKind::Timeout, false, true, false));
    }
    if line.contains("SUMMARY: libFuzzer: timeout") {
        return Some((CrashKind::Timeout, false, false, true));
    }
    if line.starts_with("ALARM: working on the last Unit") {
        return Some((CrashKind::Timeout, false, false, false));
    }
    if line.contains("ERROR: libFuzzer: deadly signal")
        || line.contains("ERROR: libFuzzer: fuzz target exited")
    {
        return Some((CrashKind::Crash, false, true, false));
    }
    if line.contains("SUMMARY: libFuzzer:") {
        return Some((CrashKind::Crash, false, false, true));
    }
    if line.contains("runtime error:") {
        return Some((CrashKind::Asan, false, true, false));
    }
    None
}

fn infer_kind_from_artifact_path(path: &str) -> Option<CrashKind> {
    let file_name = path.rsplit(['/', '\\']).next().unwrap_or(path);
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
