pub const DEFAULT_PREVIEW_BYTES_MAX: usize = 4_096;
pub const PREVIEW_BYTES_HARD_MAX: usize = 65_536;
pub const DEFAULT_INLINE_TEST_BYTES_MAX: usize = 1_024;
pub const CRASH_PAYLOAD_BYTES_MAX: usize = 16_777_216;
pub const ERROR_SUMMARY_BYTES_MAX: usize = 4_096;
pub const REPO_URL_MAX_LEN: usize = 2_048;
pub const COMMIT_SHA_HEX_LEN: usize = crate::layout::COMMIT_MAX_HEX_LEN;
pub const SHA256_PREFIX_LEN: usize = 12;

const DNS_LABEL_MAX_LEN: usize = 63;
const HEX_DUMP_ROW_BYTES: usize = 16;
const HEX_DUMP_GROUP_BYTES: usize = 8;
const HEX_DUMP_LINE_BYTES: usize = 80;
const BYTE_LITERAL_LINE_MAX: usize = 64;

const _: () = assert!(usize::BITS <= u64::BITS);
const _: () = assert!(DEFAULT_PREVIEW_BYTES_MAX > 0);
const _: () = assert!(DEFAULT_PREVIEW_BYTES_MAX <= PREVIEW_BYTES_HARD_MAX);
const _: () = assert!(DEFAULT_INLINE_TEST_BYTES_MAX > 0);
const _: () = assert!(DEFAULT_INLINE_TEST_BYTES_MAX <= PREVIEW_BYTES_HARD_MAX);
const _: () = assert!(PREVIEW_BYTES_HARD_MAX <= CRASH_PAYLOAD_BYTES_MAX);
const _: () = assert!(ERROR_SUMMARY_BYTES_MAX > 0);
const _: () = assert!(REPO_URL_MAX_LEN > "https://".len());
const _: () = assert!(COMMIT_SHA_HEX_LEN == 40);
const _: () = assert!(HEX_DUMP_GROUP_BYTES * 2 == HEX_DUMP_ROW_BYTES);
const _: () = assert!(BYTE_LITERAL_LINE_MAX >= 4);
const _: () = assert!(SHA256_PREFIX_LEN > 0);
const _: () = assert!(SHA256_PREFIX_LEN <= crate::layout::SHA256_HEX_LEN);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReportError {
    InvalidProjectSlug,
    InvalidRepoUrl,
    InvalidCommitSha,
    InvalidTarget,
    InvalidCrashPath,
    DigestMismatch { expected: crate::layout::Sha256Hex, actual: crate::layout::Sha256Hex },
    ErrorSummaryTooLong { len: usize, max: usize },
    PayloadTooLarge { len: usize, max: usize },
    InvalidPreviewLimit { limit: usize, min: usize, max: usize },
}

impl std::fmt::Display for ReportError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InvalidProjectSlug => formatter.write_str("invalid project slug"),
            Self::InvalidRepoUrl => {
                formatter.write_str("repository URL must be a valid https:// URL with a path")
            },
            Self::InvalidCommitSha => {
                write!(formatter, "commit SHA must be exactly {COMMIT_SHA_HEX_LEN} hex characters")
            },
            Self::InvalidTarget => formatter.write_str("invalid fuzz target name"),
            Self::InvalidCrashPath => formatter
                .write_str("crash path must not contain unsafe control or directional characters"),
            Self::DigestMismatch { expected, actual } => write!(
                formatter,
                "crash payload SHA-256 mismatch: expected {expected}, got {actual}"
            ),
            Self::ErrorSummaryTooLong { len, max } => {
                write!(formatter, "error summary length {len} exceeds maximum of {max} bytes")
            },
            Self::PayloadTooLarge { len, max } => {
                write!(formatter, "crash payload length {len} exceeds maximum of {max} bytes")
            },
            Self::InvalidPreviewLimit { limit, min, max } => write!(
                formatter,
                "preview byte limit {limit} must be between {min} and {max} bytes"
            ),
        }
    }
}

impl std::error::Error for ReportError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct PreviewByteLimit(usize);

impl PreviewByteLimit {
    pub const DEFAULT_PREVIEW: Self = Self(DEFAULT_PREVIEW_BYTES_MAX);
    pub const DEFAULT_INLINE_TEST: Self = Self(DEFAULT_INLINE_TEST_BYTES_MAX);
    pub const MAX: Self = Self(PREVIEW_BYTES_HARD_MAX);

    pub const fn new(bytes: usize) -> Result<Self, ReportError> {
        if bytes == 0 || bytes > PREVIEW_BYTES_HARD_MAX {
            return Err(ReportError::InvalidPreviewLimit {
                limit: bytes,
                min: 1,
                max: PREVIEW_BYTES_HARD_MAX,
            });
        }
        Ok(Self(bytes))
    }

    #[must_use]
    pub const fn get(self) -> usize {
        self.0
    }
}

impl<'de> serde::Deserialize<'de> for PreviewByteLimit {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <u64 as serde::Deserialize>::deserialize(deserializer)?;
        let Ok(bytes) = usize::try_from(raw) else {
            return Err(serde::de::Error::custom(format!(
                "preview byte limit {raw} exceeds maximum of {PREVIEW_BYTES_HARD_MAX} bytes"
            )));
        };
        Self::new(bytes).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, Copy)]
pub struct CrashReportParams<'p, 'b> {
    pub project_slug: &'p str,
    pub repo_url: &'p str,
    pub commit_sha: &'p str,
    pub target: &'p str,
    pub kind: crate::libfuzzer::CrashKind,
    pub sha256: &'p crate::layout::Sha256Hex,
    pub crash_path: &'p crate::layout::RelativePath,
    pub error_summary: Option<&'p str>,
    pub crash_bytes: &'b [u8],
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CrashReportInput<'a> {
    project_slug: String,
    repo_url: String,
    commit_sha: String,
    target: String,
    kind: crate::libfuzzer::CrashKind,
    sha256: crate::layout::Sha256Hex,
    crash_path: crate::layout::RelativePath,
    error_summary: Option<String>,
    crash_bytes: &'a [u8],
}

impl<'a> CrashReportInput<'a> {
    pub fn new(params: CrashReportParams<'_, 'a>) -> Result<Self, ReportError> {
        if crate::layout::validate_component(params.project_slug, "project_slug").is_err() {
            return Err(ReportError::InvalidProjectSlug);
        }
        if !is_valid_https_repo_url(params.repo_url) {
            return Err(ReportError::InvalidRepoUrl);
        }
        if crate::layout::validate_hex(
            params.commit_sha,
            "commit_sha",
            COMMIT_SHA_HEX_LEN,
            COMMIT_SHA_HEX_LEN,
        )
        .is_err()
        {
            return Err(ReportError::InvalidCommitSha);
        }
        if crate::layout::validate_component(params.target, "target").is_err()
            || params.target.ends_with('-')
        {
            return Err(ReportError::InvalidTarget);
        }
        if params.crash_path.as_str().chars().any(is_unsafe_control_char) {
            return Err(ReportError::InvalidCrashPath);
        }
        if params.crash_bytes.len() > CRASH_PAYLOAD_BYTES_MAX {
            return Err(ReportError::PayloadTooLarge {
                len: params.crash_bytes.len(),
                max: CRASH_PAYLOAD_BYTES_MAX,
            });
        }
        let actual_digest = crate::layout::Sha256Hex::digest(params.crash_bytes);
        if actual_digest != *params.sha256 {
            return Err(ReportError::DigestMismatch {
                expected: params.sha256.clone(),
                actual: actual_digest,
            });
        }
        let error_summary = match params.error_summary {
            Some(summary) => {
                if summary.len() > ERROR_SUMMARY_BYTES_MAX {
                    return Err(ReportError::ErrorSummaryTooLong {
                        len: summary.len(),
                        max: ERROR_SUMMARY_BYTES_MAX,
                    });
                }
                if summary.trim().is_empty() { None } else { Some(summary.to_owned()) }
            },
            None => None,
        };

        let commit_sha = params.commit_sha.to_ascii_lowercase();
        assert_eq!(commit_sha.len(), COMMIT_SHA_HEX_LEN);
        assert!(params.crash_bytes.len() <= CRASH_PAYLOAD_BYTES_MAX);
        assert!(!params.target.ends_with('-'));
        assert!(!params.crash_path.as_str().chars().any(is_unsafe_control_char));

        Ok(Self {
            project_slug: params.project_slug.to_owned(),
            repo_url: params.repo_url.to_owned(),
            commit_sha,
            target: params.target.to_owned(),
            kind: params.kind,
            sha256: params.sha256.clone(),
            crash_path: params.crash_path.clone(),
            error_summary,
            crash_bytes: params.crash_bytes,
        })
    }

    #[must_use]
    pub fn project_slug(&self) -> &str {
        &self.project_slug
    }

    #[must_use]
    pub fn repo_url(&self) -> &str {
        &self.repo_url
    }

    #[must_use]
    pub fn commit_sha(&self) -> &str {
        &self.commit_sha
    }

    #[must_use]
    pub fn commit_url(&self) -> String {
        assert!(self.repo_url.starts_with("https://"));
        assert_eq!(self.commit_sha.len(), COMMIT_SHA_HEX_LEN);
        let base = match self.repo_url.strip_suffix(".git") {
            Some(stripped)
                if !stripped.ends_with('/')
                    && !stripped.ends_with("/.")
                    && !stripped.ends_with("/..") =>
            {
                stripped
            },
            _ => &self.repo_url,
        };
        assert!(!base.ends_with('/'));
        let url = format!("{base}/commit/{}", self.commit_sha);
        assert!(url.ends_with(&self.commit_sha));
        url
    }

    #[must_use]
    pub fn target(&self) -> &str {
        &self.target
    }

    #[must_use]
    pub const fn kind(&self) -> crate::libfuzzer::CrashKind {
        self.kind
    }

    #[must_use]
    pub const fn sha256(&self) -> &crate::layout::Sha256Hex {
        &self.sha256
    }

    #[must_use]
    pub const fn crash_path(&self) -> &crate::layout::RelativePath {
        &self.crash_path
    }

    #[must_use]
    pub fn error_summary(&self) -> Option<&str> {
        self.error_summary.as_deref()
    }

    #[must_use]
    pub const fn crash_bytes(&self) -> &'a [u8] {
        self.crash_bytes
    }

    #[must_use]
    pub fn dedup_key(&self) -> String {
        assert_ne!(self.target, "");
        assert!(!self.target.ends_with('-'));
        let key = format!("{}-{}-{}", self.target, self.kind.as_str(), self.sha256);
        assert!(key.ends_with(self.sha256.as_str()));
        key
    }
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct PayloadPreview {
    total_bytes: u64,
    shown_bytes: u64,
    hex_dump: String,
    base64: String,
}

impl PayloadPreview {
    fn from_parts(
        total_bytes: u64,
        shown_bytes: u64,
        hex_dump: String,
        base64: String,
    ) -> Result<Self, &'static str> {
        if shown_bytes > total_bytes {
            return Err("shown_bytes must not exceed total_bytes");
        }
        if shown_bytes > usize_to_u64(PREVIEW_BYTES_HARD_MAX) {
            return Err("shown_bytes exceeds PREVIEW_BYTES_HARD_MAX");
        }
        if total_bytes == 0 {
            if !hex_dump.is_empty() || !base64.is_empty() {
                return Err("empty payload preview must have empty hex_dump and base64");
            }
        } else {
            if shown_bytes == 0 {
                return Err("non-empty payload preview must show at least 1 byte");
            }
            if hex_dump.is_empty() {
                return Err("non-empty payload preview must have non-empty hex_dump");
            }
            let Ok(shown_len) = usize::try_from(shown_bytes) else {
                unreachable!("shown_bytes is bounded by PREVIEW_BYTES_HARD_MAX");
            };
            if !is_valid_base64_for_len(&base64, shown_len) {
                return Err("payload preview base64 does not match shown_bytes");
            }
        }
        assert!(shown_bytes <= total_bytes);
        assert!(shown_bytes <= usize_to_u64(PREVIEW_BYTES_HARD_MAX));
        Ok(Self { total_bytes, shown_bytes, hex_dump, base64 })
    }

    #[must_use]
    pub const fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    #[must_use]
    pub const fn shown_bytes(&self) -> u64 {
        self.shown_bytes
    }

    #[must_use]
    pub const fn is_truncated(&self) -> bool {
        self.shown_bytes < self.total_bytes
    }

    #[must_use]
    pub fn hex_dump(&self) -> &str {
        &self.hex_dump
    }

    #[must_use]
    pub fn base64(&self) -> &str {
        &self.base64
    }

    #[must_use]
    pub fn summary(&self) -> String {
        format_payload_summary(self.total_bytes, self.shown_bytes)
    }
}

impl<'de> serde::Deserialize<'de> for PayloadPreview {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        struct RawPayloadPreview {
            total_bytes: u64,
            shown_bytes: u64,
            hex_dump: String,
            base64: String,
        }

        let raw = <RawPayloadPreview as serde::Deserialize>::deserialize(deserializer)?;
        Self::from_parts(raw.total_bytes, raw.shown_bytes, raw.hex_dump, raw.base64)
            .map_err(serde::de::Error::custom)
    }
}

#[must_use]
pub fn format_payload_preview(bytes: &[u8], limit: PreviewByteLimit) -> PayloadPreview {
    let max_bytes = limit.get();
    assert!(max_bytes >= 1);
    assert!(max_bytes <= PREVIEW_BYTES_HARD_MAX);

    let total_bytes = bytes.len();
    let shown_bytes = total_bytes.min(max_bytes);
    let truncated = total_bytes > shown_bytes;
    let shown = &bytes[..shown_bytes];
    let hex_dump = format_hex_dump(shown, total_bytes, truncated);
    let base64 = encode_base64(shown);

    assert!(shown_bytes <= total_bytes);
    assert!(shown_bytes <= max_bytes);
    assert_eq!(truncated, total_bytes > shown_bytes);

    let Ok(preview) = PayloadPreview::from_parts(
        usize_to_u64(total_bytes),
        usize_to_u64(shown_bytes),
        hex_dump,
        base64,
    ) else {
        unreachable!("format_payload_preview satisfies PayloadPreview invariants");
    };
    preview
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize)]
pub struct ReproducerCommand {
    run_command: String,
    inline_script: Option<String>,
}

impl ReproducerCommand {
    fn from_parts(
        run_command: String,
        inline_script: Option<String>,
    ) -> Result<Self, &'static str> {
        if run_command.is_empty() {
            return Err("reproducer run_command must not be empty");
        }
        if inline_script.as_deref().is_some_and(str::is_empty) {
            return Err("reproducer inline_script must not be empty");
        }
        assert_ne!(run_command, "");
        Ok(Self { run_command, inline_script })
    }

    #[must_use]
    pub fn run_command(&self) -> &str {
        &self.run_command
    }

    #[must_use]
    pub fn inline_script(&self) -> Option<&str> {
        self.inline_script.as_deref()
    }

    #[must_use]
    pub fn preferred(&self) -> &str {
        match &self.inline_script {
            Some(script) => script.as_str(),
            None => self.run_command.as_str(),
        }
    }
}

impl<'de> serde::Deserialize<'de> for ReproducerCommand {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        #[derive(serde::Deserialize)]
        struct RawReproducerCommand {
            run_command: String,
            inline_script: Option<String>,
        }

        let raw = <RawReproducerCommand as serde::Deserialize>::deserialize(deserializer)?;
        Self::from_parts(raw.run_command, raw.inline_script).map_err(serde::de::Error::custom)
    }
}

#[must_use]
pub fn format_reproducer_command(input: &CrashReportInput<'_>) -> ReproducerCommand {
    format_reproducer_command_with_limit(input, PreviewByteLimit::DEFAULT_PREVIEW)
}

#[must_use]
pub fn format_reproducer_command_with_limit(
    input: &CrashReportInput<'_>,
    limit: PreviewByteLimit,
) -> ReproducerCommand {
    let max_inline_bytes = limit.get();
    assert!(max_inline_bytes >= 1);
    assert!(max_inline_bytes <= PREVIEW_BYTES_HARD_MAX);
    let encoded =
        (input.crash_bytes().len() <= max_inline_bytes).then(|| encode_base64(input.crash_bytes()));
    build_reproducer_command(input, encoded.as_deref())
}

fn build_reproducer_command(
    input: &CrashReportInput<'_>,
    inline_base64: Option<&str>,
) -> ReproducerCommand {
    assert!(!input.target().starts_with('-'));

    let quoted_target = posix_single_quote(input.target());
    let crash_file = reproducer_crash_file(input.crash_path());
    let quoted_file = posix_single_quote(&crash_file);
    let run_command = format!("cargo fuzz run {quoted_target} {quoted_file}");

    let inline_script = inline_base64.map(|encoded| {
        assert!(!encoded.contains('\''));
        format!("printf '%s' '{encoded}' | base64 -d > {quoted_file} && {run_command}")
    });

    assert_eq!(inline_script.is_some(), inline_base64.is_some());

    let Ok(command) = ReproducerCommand::from_parts(run_command, inline_script) else {
        unreachable!("build_reproducer_command produces non-empty commands");
    };
    command
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RenderedIssue {
    pub title: String,
    pub body: String,
    pub dedup_key: String,
}

#[must_use]
pub fn render_github_issue(input: &CrashReportInput<'_>) -> RenderedIssue {
    render_github_issue_with_limit(input, PreviewByteLimit::DEFAULT_PREVIEW)
}

#[must_use]
pub fn render_github_issue_with_limit(
    input: &CrashReportInput<'_>,
    limit: PreviewByteLimit,
) -> RenderedIssue {
    let max_payload_bytes = limit.get();
    assert!(max_payload_bytes >= 1);
    assert!(max_payload_bytes <= PREVIEW_BYTES_HARD_MAX);

    let total_bytes = input.crash_bytes().len();
    let shown_bytes = total_bytes.min(max_payload_bytes);
    let base64_payload = encode_base64(&input.crash_bytes()[..shown_bytes]);
    let inline_base64 = (total_bytes <= max_payload_bytes).then_some(base64_payload.as_str());
    let reproducer = build_reproducer_command(input, inline_base64);
    let dedup_key = input.dedup_key();
    let sha_prefix = &input.sha256().as_str()[..SHA256_PREFIX_LEN];
    let title = format!("fuzz({}): {} ({sha_prefix})", input.target(), input.kind().as_str());

    let commit_url = input.commit_url();
    let artifact_code = format_inline_code(input.crash_path().as_str());
    let payload_summary =
        format_payload_summary(usize_to_u64(total_bytes), usize_to_u64(shown_bytes));

    let mut body = String::with_capacity(base64_payload.len().saturating_add(512));
    body.push_str("## Fuzz Crash Report\n\n");
    fmt_into(&mut body, format_args!("- **Project:** `{}`\n", input.project_slug()));
    fmt_into(&mut body, format_args!("- **Target:** `{}`\n", input.target()));
    fmt_into(&mut body, format_args!("- **Kind:** `{}`\n", input.kind().as_str()));
    fmt_into(&mut body, format_args!("- **Commit:** [`{}`]({commit_url})\n", input.commit_sha()));
    fmt_into(&mut body, format_args!("- **SHA-256:** `{}`\n", input.sha256()));
    fmt_into(&mut body, format_args!("- **Artifact:** {artifact_code}\n"));
    fmt_into(&mut body, format_args!("- **Size:** {total_bytes} bytes\n"));
    fmt_into(&mut body, format_args!("- **Dedup key:** `{dedup_key}`\n"));

    if let Some(summary) = input.error_summary() {
        let sanitized = sanitize_excerpt(summary);
        body.push_str("\n### Error Summary\n\n");
        push_fenced_code_block(&mut body, "text", &sanitized);
    }

    body.push_str("\n### Reproducer\n\n");
    if reproducer.inline_script().is_none() {
        fmt_into(
            &mut body,
            format_args!(
                "Payload exceeds inline limit ({max_payload_bytes} bytes); \
                 download the crash artifact first, then run:\n\n"
            ),
        );
    }
    push_fenced_code_block(&mut body, "sh", reproducer.preferred());

    body.push_str("\n### Payload (Base64)\n\n");
    fmt_into(&mut body, format_args!("{payload_summary}\n"));
    if !base64_payload.is_empty() {
        body.push('\n');
        push_fenced_code_block(&mut body, "text", &base64_payload);
    }

    assert_ne!(title, "");
    assert!(!title.contains('\n'));
    assert!(body.ends_with('\n'));
    assert_ne!(dedup_key, "");

    RenderedIssue { title, body, dedup_key }
}

#[must_use]
pub fn regression_test_name(input: &CrashReportInput<'_>) -> String {
    let target_snake = to_snake_case_segment(input.target());
    let sha_prefix = &input.sha256().as_str()[..SHA256_PREFIX_LEN];
    let name = format!("regression_{target_snake}_{}_{sha_prefix}", input.kind().as_str());
    assert_ne!(name, "");
    assert!(name.as_bytes()[0].is_ascii_lowercase());
    assert!(!name.ends_with('_'));
    assert!(!name.contains("__"));
    assert!(
        name.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
    );
    name
}

#[must_use]
pub fn render_regression_test(input: &CrashReportInput<'_>) -> String {
    render_regression_test_with_limit(input, PreviewByteLimit::DEFAULT_INLINE_TEST)
}

#[must_use]
pub fn render_regression_test_with_limit(
    input: &CrashReportInput<'_>,
    limit: PreviewByteLimit,
) -> String {
    let max_inline_bytes = limit.get();
    assert!(max_inline_bytes >= 1);
    assert!(max_inline_bytes <= PREVIEW_BYTES_HARD_MAX);

    let fn_name = regression_test_name(input);
    let target_call = target_call_ident(input.target());
    let mut out = String::with_capacity(128);
    out.push_str("#[test]\n");
    fmt_into(&mut out, format_args!("fn {fn_name}() {{\n"));

    if input.crash_bytes().len() <= max_inline_bytes {
        let literal = format_rust_byte_literal(input.crash_bytes());
        fmt_into(&mut out, format_args!("    let input: &[u8] = {literal};\n"));
    } else {
        let escaped_file = escape_rust_string_literal(input.crash_path().file_name());
        fmt_into(
            &mut out,
            format_args!("    let input: &[u8] = include_bytes!(\"{escaped_file}\");\n"),
        );
    }

    fmt_into(&mut out, format_args!("    {target_call}(input);\n"));
    out.push_str("}\n");

    assert!(out.starts_with("#[test]\nfn "));
    assert!(out.ends_with("}\n"));
    out
}

#[must_use]
pub fn posix_single_quote(value: &str) -> String {
    let mut out = String::with_capacity(value.len().saturating_add(2));
    out.push('\'');
    for ch in value.chars() {
        if ch == '\'' {
            out.push_str("'\\''");
        } else {
            out.push(ch);
        }
    }
    out.push('\'');
    assert!(out.starts_with('\''));
    assert!(out.ends_with('\''));
    assert!(out.len() >= value.len().saturating_add(2));
    out
}

fn format_payload_summary(total_bytes: u64, shown_bytes: u64) -> String {
    assert!(shown_bytes <= total_bytes);
    assert!(shown_bytes <= usize_to_u64(PREVIEW_BYTES_HARD_MAX));
    if total_bytes == 0 {
        return "0 bytes (empty)".to_owned();
    }
    if shown_bytes < total_bytes {
        return format!("showing first {shown_bytes} of {total_bytes} bytes (truncated)");
    }
    format!("{total_bytes} bytes (complete)")
}

fn is_valid_base64_for_len(encoded: &str, byte_len: usize) -> bool {
    let expected_len = byte_len.div_ceil(3).saturating_mul(4);
    if encoded.len() != expected_len {
        return false;
    }
    let bytes = encoded.as_bytes();
    let expected_padding = (3 - (byte_len % 3)) % 3;
    let payload_end = bytes.len() - expected_padding;
    bytes[..payload_end]
        .iter()
        .all(|byte| byte.is_ascii_alphanumeric() || *byte == b'+' || *byte == b'/')
        && bytes[payload_end..].iter().all(|byte| *byte == b'=')
}

fn usize_to_u64(value: usize) -> u64 {
    let Ok(converted) = u64::try_from(value) else {
        unreachable!("usize fits in u64 on supported targets");
    };
    converted
}

fn fmt_into(out: &mut String, args: std::fmt::Arguments<'_>) {
    let Ok(()) = std::fmt::Write::write_fmt(out, args) else {
        unreachable!("writing into String is infallible");
    };
}

fn reproducer_crash_file(path: &crate::layout::RelativePath) -> String {
    let file_name = path.file_name();
    assert!(!file_name.chars().any(is_unsafe_control_char));
    let safe_name =
        if file_name.starts_with('-') { format!("./{file_name}") } else { file_name.to_owned() };
    assert_ne!(safe_name, "");
    assert!(!safe_name.starts_with('-'));
    safe_name
}

fn encode_base64(bytes: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    assert!(bytes.len() <= PREVIEW_BYTES_HARD_MAX);
    let output_len = bytes.len().div_ceil(3).saturating_mul(4);
    let mut out = String::with_capacity(output_len);
    for chunk in bytes.chunks(3) {
        let b0 = chunk[0];
        out.push(char::from(ALPHABET[usize::from(b0 >> 2)]));
        match chunk.len() {
            1 => {
                out.push(char::from(ALPHABET[usize::from((b0 & 0x03) << 4)]));
                out.push('=');
                out.push('=');
            },
            2 => {
                let b1 = chunk[1];
                out.push(char::from(ALPHABET[usize::from(((b0 & 0x03) << 4) + (b1 >> 4))]));
                out.push(char::from(ALPHABET[usize::from((b1 & 0x0f) << 2)]));
                out.push('=');
            },
            3 => {
                let b1 = chunk[1];
                let b2 = chunk[2];
                out.push(char::from(ALPHABET[usize::from(((b0 & 0x03) << 4) + (b1 >> 4))]));
                out.push(char::from(ALPHABET[usize::from(((b1 & 0x0f) << 2) + (b2 >> 6))]));
                out.push(char::from(ALPHABET[usize::from(b2 & 0x3f)]));
            },
            _ => unreachable!("chunks(3) yields 1, 2, or 3 bytes"),
        }
    }
    assert_eq!(out.len(), output_len);
    assert!(out.len().is_multiple_of(4));
    out
}

fn format_hex_dump(shown: &[u8], total_bytes: usize, truncated: bool) -> String {
    const HEX: &[u8; 16] = b"0123456789abcdef";
    assert!(shown.len() <= PREVIEW_BYTES_HARD_MAX);
    assert!(shown.len() <= total_bytes);
    assert_eq!(truncated, total_bytes > shown.len());
    if shown.is_empty() {
        assert!(!truncated);
        return String::new();
    }
    let row_count = shown.len().div_ceil(HEX_DUMP_ROW_BYTES);
    let mut out = String::with_capacity(row_count.saturating_mul(HEX_DUMP_LINE_BYTES));
    for (row_index, chunk) in shown.chunks(HEX_DUMP_ROW_BYTES).enumerate() {
        let offset = row_index.saturating_mul(HEX_DUMP_ROW_BYTES);
        fmt_into(&mut out, format_args!("{offset:08x}: "));
        for column_index in 0..HEX_DUMP_ROW_BYTES {
            if column_index == HEX_DUMP_GROUP_BYTES {
                out.push(' ');
            }
            if let Some(&byte) = chunk.get(column_index) {
                out.push(char::from(HEX[usize::from(byte >> 4)]));
                out.push(char::from(HEX[usize::from(byte & 0x0f)]));
                out.push(' ');
            } else {
                out.push_str("   ");
            }
        }
        out.push_str(" |");
        for &byte in chunk {
            if (0x20..=0x7e).contains(&byte) {
                out.push(char::from(byte));
            } else {
                out.push('.');
            }
        }
        out.push('|');
        if row_index + 1 < row_count || truncated {
            out.push('\n');
        }
    }
    if truncated {
        fmt_into(
            &mut out,
            format_args!("... (truncated: showing {} of {total_bytes} bytes)", shown.len()),
        );
    }
    assert_ne!(out, "");
    out
}

fn sanitize_excerpt(raw: &str) -> String {
    assert!(raw.len() <= ERROR_SUMMARY_BYTES_MAX);
    let mut out = String::with_capacity(raw.len());
    let mut chars = raw.chars().peekable();
    while let Some(ch) = chars.next() {
        if ch == '\r' {
            if chars.peek() == Some(&'\n') {
                let consumed = chars.next();
                assert_eq!(consumed, Some('\n'));
            }
            out.push('\n');
        } else if ch == '\n' || ch == '\t' {
            out.push(ch);
        } else if is_unsafe_control_char(ch) {
            let code = u32::from(ch);
            if code <= 0x7f {
                fmt_into(&mut out, format_args!("\\x{code:02x}"));
            } else {
                fmt_into(&mut out, format_args!("\\u{{{code:04x}}}"));
            }
        } else {
            out.push(ch);
        }
    }
    assert!(!out.contains('\r'));
    out
}

const fn is_unsafe_control_char(ch: char) -> bool {
    ch.is_control()
        || matches!(
            ch,
            '\u{061c}'
                | '\u{200e}'
                | '\u{200f}'
                | '\u{2028}'
                | '\u{2029}'
                | '\u{202a}'..='\u{202e}'
                | '\u{2066}'..='\u{2069}'
        )
}

fn longest_backtick_run(text: &str) -> usize {
    let mut best: usize = 0;
    let mut current: usize = 0;
    for byte in text.bytes() {
        if byte == b'`' {
            current += 1;
            best = best.max(current);
        } else {
            current = 0;
        }
    }
    assert!(best <= text.len());
    best
}

fn push_fenced_code_block(out: &mut String, lang: &str, content: &str) {
    assert!(!lang.contains('`'));
    assert!(!lang.contains('\n'));
    let fence_len = longest_backtick_run(content).saturating_add(1).max(3);
    assert!(fence_len >= 3);
    for _ in 0..fence_len {
        out.push('`');
    }
    out.push_str(lang);
    out.push('\n');
    out.push_str(content);
    if !content.is_empty() && !content.ends_with('\n') {
        out.push('\n');
    }
    for _ in 0..fence_len {
        out.push('`');
    }
    out.push('\n');
    assert!(out.ends_with('\n'));
}

fn format_inline_code(text: &str) -> String {
    assert_ne!(text, "");
    assert!(!text.chars().any(is_unsafe_control_char));
    let ticks = longest_backtick_run(text).saturating_add(1);
    assert!(ticks >= 1);
    let needs_padding = text.starts_with('`')
        || text.ends_with('`')
        || (text.starts_with(' ') && text.ends_with(' ') && text.bytes().any(|byte| byte != b' '));
    let mut out =
        String::with_capacity(text.len().saturating_add(ticks.saturating_mul(2).saturating_add(2)));
    for _ in 0..ticks {
        out.push('`');
    }
    if needs_padding {
        out.push(' ');
    }
    out.push_str(text);
    if needs_padding {
        out.push(' ');
    }
    for _ in 0..ticks {
        out.push('`');
    }
    assert!(out.starts_with('`'));
    assert!(out.ends_with('`'));
    out
}

fn to_snake_case_segment(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = String::with_capacity(bytes.len());
    let mut need_sep = false;
    let mut prev_lower_or_digit = false;
    let mut prev_upper = false;
    for (index, &byte) in bytes.iter().enumerate() {
        if byte.is_ascii_alphanumeric() {
            let next_is_lower = bytes.get(index + 1).is_some_and(u8::is_ascii_lowercase);
            let upper_boundary =
                byte.is_ascii_uppercase() && (prev_lower_or_digit || (prev_upper && next_is_lower));
            if !out.is_empty() && (need_sep || upper_boundary) {
                out.push('_');
            }
            out.push(char::from(byte.to_ascii_lowercase()));
            need_sep = false;
            prev_lower_or_digit = byte.is_ascii_lowercase() || byte.is_ascii_digit();
            prev_upper = byte.is_ascii_uppercase();
        } else {
            need_sep = true;
            prev_lower_or_digit = false;
            prev_upper = false;
        }
    }
    let result = if out.is_empty() { "target".to_owned() } else { out };
    assert_ne!(result, "");
    assert!(!result.starts_with('_'));
    assert!(!result.ends_with('_'));
    assert!(!result.contains("__"));
    result
}

fn target_call_ident(target: &str) -> String {
    let candidate = to_snake_case_segment(target);
    let starts_with_letter = candidate.as_bytes().first().is_some_and(u8::is_ascii_lowercase);
    let ident = if starts_with_letter && !is_rust_keyword(&candidate) {
        candidate
    } else {
        "fuzz_target".to_owned()
    };
    assert_ne!(ident, "");
    assert!(ident.as_bytes()[0].is_ascii_lowercase());
    assert!(!is_rust_keyword(&ident));
    ident
}

fn is_rust_keyword(ident: &str) -> bool {
    matches!(
        ident,
        "as" | "async"
            | "await"
            | "break"
            | "const"
            | "continue"
            | "crate"
            | "dyn"
            | "else"
            | "enum"
            | "extern"
            | "false"
            | "fn"
            | "for"
            | "if"
            | "impl"
            | "in"
            | "let"
            | "loop"
            | "match"
            | "mod"
            | "move"
            | "mut"
            | "pub"
            | "ref"
            | "return"
            | "self"
            | "static"
            | "struct"
            | "super"
            | "trait"
            | "true"
            | "type"
            | "unsafe"
            | "use"
            | "where"
            | "while"
            | "abstract"
            | "become"
            | "box"
            | "do"
            | "final"
            | "gen"
            | "macro"
            | "override"
            | "priv"
            | "try"
            | "typeof"
            | "unsized"
            | "virtual"
            | "yield"
    )
}

#[derive(Clone, Copy)]
struct EscapedRustByte {
    bytes: [u8; 4],
    len: usize,
}

impl EscapedRustByte {
    fn from_byte(byte: u8) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let (bytes, len) = match byte {
            b'\\' => (*b"\\\\  ", 2),
            b'"' => (*b"\\\"  ", 2),
            b'\n' => (*b"\\n  ", 2),
            b'\r' => (*b"\\r  ", 2),
            b'\t' => (*b"\\t  ", 2),
            0x20..=0x7e => ([byte, 0, 0, 0], 1),
            _ => ([b'\\', b'x', HEX[usize::from(byte >> 4)], HEX[usize::from(byte & 0x0f)]], 4),
        };
        assert!(len >= 1);
        assert!(len <= 4);
        Self { bytes, len }
    }

    fn as_str(&self) -> &str {
        assert!(self.len >= 1);
        assert!(self.len <= 4);
        let Ok(text) = std::str::from_utf8(&self.bytes[..self.len]) else {
            unreachable!("escaped Rust byte tokens are pure ASCII");
        };
        text
    }
}

fn single_line_escaped_len(bytes: &[u8]) -> Option<usize> {
    let mut total: usize = 0;
    for &byte in bytes {
        total = total.saturating_add(EscapedRustByte::from_byte(byte).len);
        if total > BYTE_LITERAL_LINE_MAX {
            return None;
        }
    }
    assert!(total <= BYTE_LITERAL_LINE_MAX);
    Some(total)
}

fn format_rust_byte_literal(bytes: &[u8]) -> String {
    assert!(bytes.len() <= PREVIEW_BYTES_HARD_MAX);
    if bytes.is_empty() {
        return "b\"\"".to_owned();
    }

    if let Some(total_escaped_len) = single_line_escaped_len(bytes) {
        let mut out = String::with_capacity(total_escaped_len + 3);
        out.push_str("b\"");
        for &byte in bytes {
            let escaped = EscapedRustByte::from_byte(byte);
            out.push_str(escaped.as_str());
        }
        out.push('"');
        assert_eq!(out.len(), total_escaped_len + 3);
        return out;
    }

    let mut out = String::with_capacity(bytes.len().saturating_mul(2).saturating_add(32));
    out.push_str("b\"\\\n        ");
    let mut line_len: usize = 0;
    for &byte in bytes {
        let escaped = EscapedRustByte::from_byte(byte);
        let raw_token = escaped.as_str();
        if line_len + raw_token.len() > BYTE_LITERAL_LINE_MAX {
            out.push_str("\\\n        ");
            line_len = 0;
        }
        let token = if line_len == 0 && byte == b' ' { "\\x20" } else { raw_token };
        out.push_str(token);
        line_len += token.len();
        assert!(line_len <= BYTE_LITERAL_LINE_MAX);
    }
    out.push('"');
    assert!(out.starts_with("b\""));
    assert!(out.ends_with('"'));
    out
}

fn escape_rust_string_literal(raw: &str) -> String {
    assert!(!raw.contains('\\'));
    assert!(!raw.chars().any(is_unsafe_control_char));
    let mut out = String::with_capacity(raw.len());
    for ch in raw.chars() {
        if ch == '"' {
            out.push_str("\\\"");
        } else {
            out.push(ch);
        }
    }
    assert!(out.len() >= raw.len());
    out
}

fn is_valid_https_repo_url(value: &str) -> bool {
    if value.len() > REPO_URL_MAX_LEN {
        return false;
    }
    let Some(rest) = value.strip_prefix("https://") else {
        return false;
    };
    let Some((authority, path)) = rest.split_once('/') else {
        return false;
    };
    is_valid_authority(authority) && is_valid_url_path(path)
}

fn is_valid_authority(authority: &str) -> bool {
    let (host, port) = match authority.split_once(':') {
        Some((left, right)) => (left, Some(right)),
        None => (authority, None),
    };
    if let Some(port_value) = port
        && !is_valid_port(port_value)
    {
        return false;
    }
    host.split('.').all(is_valid_host_label)
}

fn is_valid_host_label(label: &str) -> bool {
    if label.is_empty() || label.len() > DNS_LABEL_MAX_LEN {
        return false;
    }
    assert_ne!(label, "");
    let bytes = label.as_bytes();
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

fn is_valid_url_path(path: &str) -> bool {
    assert!(path.len() < REPO_URL_MAX_LEN);
    path.split('/').all(|segment| {
        !segment.is_empty()
            && segment != "."
            && segment != ".."
            && segment.bytes().all(is_valid_url_path_byte)
    })
}

const fn is_valid_url_path_byte(byte: u8) -> bool {
    byte.is_ascii_graphic()
        && !matches!(byte, b'?' | b'#' | b'"' | b'\'' | b'<' | b'>' | b'`' | b'\\' | b'(' | b')')
}
