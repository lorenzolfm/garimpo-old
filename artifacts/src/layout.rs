use sha2::Digest as _;

pub const PATH_BYTES_MAX: usize = 4096;
pub const SEGMENT_BYTES_MAX: usize = 255;
pub const SHA256_HEX_LEN: usize = 64;
pub const COMMIT_MIN_HEX_LEN: usize = 7;
pub const COMMIT_MAX_HEX_LEN: usize = 40;

const _: () = assert!(SEGMENT_BYTES_MAX <= PATH_BYTES_MAX);
const _: () = assert!(SHA256_HEX_LEN == 64);
const _: () = assert!(COMMIT_MIN_HEX_LEN <= COMMIT_MAX_HEX_LEN);
const _: () = assert!("projects/".len() + SEGMENT_BYTES_MAX <= PATH_BYTES_MAX);

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum PathError {
    Empty,
    Absolute,
    TrailingSlash,
    ContainsNul,
    ContainsBackslash,
    ControlCharacter,
    EmptySegment,
    TraversalSegment,
    TooLong { len: usize, max: usize },
    InvalidComponent { field: &'static str },
    InvalidHex { field: &'static str },
}

impl std::fmt::Display for PathError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("path is empty"),
            Self::Absolute => formatter.write_str("path must be relative, without a leading '/'"),
            Self::TrailingSlash => formatter.write_str("path must not end with '/'"),
            Self::ContainsNul => formatter.write_str("path must not contain NUL bytes"),
            Self::ContainsBackslash => formatter.write_str("path must not contain '\\'"),
            Self::ControlCharacter => {
                formatter.write_str("path must not contain ASCII control characters")
            },
            Self::EmptySegment => formatter.write_str("path must not contain empty segments"),
            Self::TraversalSegment => {
                formatter.write_str("path must not contain '.' or '..' segments")
            },
            Self::TooLong { len, max } => {
                write!(formatter, "path length {len} exceeds maximum of {max} bytes")
            },
            Self::InvalidComponent { field } => {
                write!(formatter, "invalid path component for {field}")
            },
            Self::InvalidHex { field } => {
                write!(formatter, "invalid hexadecimal value for {field}")
            },
        }
    }
}

impl std::error::Error for PathError {}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct Sha256Hex(String);

impl Sha256Hex {
    #[must_use]
    pub fn digest(bytes: &[u8]) -> Self {
        const HEX: &[u8; 16] = b"0123456789abcdef";
        let hash = sha2::Sha256::digest(bytes);
        let mut out = String::with_capacity(SHA256_HEX_LEN);
        for byte in hash {
            out.push(char::from(HEX[usize::from(byte >> 4)]));
            out.push(char::from(HEX[usize::from(byte & 0x0f)]));
        }
        assert_eq!(out.len(), SHA256_HEX_LEN);
        Self(out)
    }

    pub fn parse(text: &str) -> Result<Self, PathError> {
        validate_hex(text, "sha256", SHA256_HEX_LEN, SHA256_HEX_LEN)?;
        let normalized = text.to_ascii_lowercase();
        assert_eq!(normalized.len(), SHA256_HEX_LEN);
        Ok(Self(normalized))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl AsRef<str> for Sha256Hex {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for Sha256Hex {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<'de> serde::Deserialize<'de> for Sha256Hex {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, serde::Serialize)]
#[serde(transparent)]
pub struct RelativePath(String);

impl RelativePath {
    pub fn parse(raw: &str) -> Result<Self, PathError> {
        if raw.is_empty() {
            return Err(PathError::Empty);
        }
        if raw.len() > PATH_BYTES_MAX {
            return Err(PathError::TooLong { len: raw.len(), max: PATH_BYTES_MAX });
        }
        if raw.starts_with('/') {
            return Err(PathError::Absolute);
        }
        if raw.ends_with('/') {
            return Err(PathError::TrailingSlash);
        }
        for byte in raw.bytes() {
            if byte == 0 {
                return Err(PathError::ContainsNul);
            }
            if byte == b'\\' {
                return Err(PathError::ContainsBackslash);
            }
            if byte < 0x20 || byte == 0x7f {
                return Err(PathError::ControlCharacter);
            }
        }
        for segment in raw.split('/') {
            if segment.is_empty() {
                return Err(PathError::EmptySegment);
            }
            if segment == "." || segment == ".." {
                return Err(PathError::TraversalSegment);
            }
            if segment.len() > SEGMENT_BYTES_MAX {
                return Err(PathError::TooLong { len: segment.len(), max: SEGMENT_BYTES_MAX });
            }
        }
        Ok(Self(raw.to_owned()))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }

    #[must_use]
    pub fn segments(&self) -> std::str::Split<'_, char> {
        self.0.split('/')
    }

    #[must_use]
    pub fn file_name(&self) -> &str {
        let name = match self.0.rsplit_once('/') {
            Some((_, name)) => name,
            None => &self.0,
        };
        assert_ne!(name, "");
        name
    }

    pub fn join_segment(&self, segment: &str) -> Result<Self, PathError> {
        if segment.contains('/') {
            return Err(PathError::InvalidComponent { field: "segment" });
        }
        let parsed = Self::parse(segment)?;
        self.join_relative(&parsed)
    }

    pub fn join_relative(&self, suffix: &Self) -> Result<Self, PathError> {
        let len = self.0.len().saturating_add(1).saturating_add(suffix.0.len());
        if len > PATH_BYTES_MAX {
            return Err(PathError::TooLong { len, max: PATH_BYTES_MAX });
        }
        let mut combined = String::with_capacity(len);
        combined.push_str(&self.0);
        combined.push('/');
        combined.push_str(&suffix.0);
        assert_eq!(combined.len(), len);
        assert!(combined.len() <= PATH_BYTES_MAX);
        Ok(Self(combined))
    }

    #[must_use]
    pub fn starts_with_dir(&self, prefix: &Self) -> bool {
        self.0 == prefix.0
            || self.0.strip_prefix(&prefix.0).is_some_and(|rest| rest.starts_with('/'))
    }
}

impl AsRef<str> for RelativePath {
    fn as_ref(&self) -> &str {
        &self.0
    }
}

impl std::fmt::Display for RelativePath {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl<'de> serde::Deserialize<'de> for RelativePath {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: serde::Deserializer<'de>,
    {
        let raw = <String as serde::Deserialize>::deserialize(deserializer)?;
        Self::parse(&raw).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct Layout {
    project_slug: String,
}

impl Layout {
    pub fn for_project(project_slug: &str) -> Result<Self, PathError> {
        validate_component(project_slug, "project_slug")?;
        Ok(Self { project_slug: project_slug.to_owned() })
    }

    #[must_use]
    pub fn project_slug(&self) -> &str {
        &self.project_slug
    }

    #[must_use]
    pub fn project_dir(&self) -> RelativePath {
        let raw = format!("projects/{}", self.project_slug);
        assert!(raw.len() <= PATH_BYTES_MAX);
        assert_ne!(self.project_slug, "");
        RelativePath(raw)
    }

    pub fn corpus_dir(&self, target: &str) -> Result<RelativePath, PathError> {
        validate_component(target, "target")?;
        RelativePath::parse(&format!("projects/{}/corpus/{target}", self.project_slug))
    }

    pub fn crashes_dir(&self, run_id: &str) -> Result<RelativePath, PathError> {
        validate_component(run_id, "run_id")?;
        RelativePath::parse(&format!("projects/{}/crashes/{run_id}", self.project_slug))
    }

    pub fn crash_artifact(
        &self,
        run_id: &str,
        target: &str,
        commit: &str,
        kind: crate::libfuzzer::CrashKind,
        sha256: &Sha256Hex,
    ) -> Result<RelativePath, PathError> {
        validate_component(run_id, "run_id")?;
        validate_component(target, "target")?;
        if target.ends_with('-') {
            return Err(PathError::InvalidComponent { field: "target" });
        }
        validate_hex(commit, "commit", COMMIT_MIN_HEX_LEN, COMMIT_MAX_HEX_LEN)?;
        let commit_lower = commit.to_ascii_lowercase();
        let file = format!("{target}-{commit_lower}-{}-{sha256}", kind.as_str());
        if file.len() > SEGMENT_BYTES_MAX {
            return Err(PathError::TooLong { len: file.len(), max: SEGMENT_BYTES_MAX });
        }
        let path =
            RelativePath::parse(&format!("projects/{}/crashes/{run_id}/{file}", self.project_slug));
        assert!(path.is_ok());
        path
    }

    pub fn crash_artifact_for_bytes(
        &self,
        run_id: &str,
        target: &str,
        commit: &str,
        kind: crate::libfuzzer::CrashKind,
        bytes: &[u8],
    ) -> Result<RelativePath, PathError> {
        let digest = Sha256Hex::digest(bytes);
        self.crash_artifact(run_id, target, commit, kind, &digest)
    }

    pub fn report_dir(&self, run_id: &str) -> Result<RelativePath, PathError> {
        validate_component(run_id, "run_id")?;
        RelativePath::parse(&format!("projects/{}/reports/{run_id}", self.project_slug))
    }

    pub fn mutation_report(&self, run_id: &str) -> Result<RelativePath, PathError> {
        validate_component(run_id, "run_id")?;
        RelativePath::parse(&format!(
            "projects/{}/reports/{run_id}/outcomes.json",
            self.project_slug
        ))
    }

    pub fn run_log(&self, run_id: &str) -> Result<RelativePath, PathError> {
        validate_component(run_id, "run_id")?;
        let file = format!("{run_id}.log");
        if file.len() > SEGMENT_BYTES_MAX {
            return Err(PathError::TooLong { len: file.len(), max: SEGMENT_BYTES_MAX });
        }
        RelativePath::parse(&format!("projects/{}/logs/{file}", self.project_slug))
    }
}

pub(crate) fn validate_component(value: &str, field: &'static str) -> Result<(), PathError> {
    if value.is_empty() {
        return Err(PathError::Empty);
    }
    if value.len() > SEGMENT_BYTES_MAX {
        return Err(PathError::TooLong { len: value.len(), max: SEGMENT_BYTES_MAX });
    }
    if value == "." || value == ".." {
        return Err(PathError::TraversalSegment);
    }
    for byte in value.bytes() {
        if byte == 0 {
            return Err(PathError::ContainsNul);
        }
        if byte == b'\\' {
            return Err(PathError::ContainsBackslash);
        }
        if byte < 0x20 || byte == 0x7f {
            return Err(PathError::ControlCharacter);
        }
    }
    if value.starts_with('.') || value.starts_with('-') {
        return Err(PathError::InvalidComponent { field });
    }
    if !value.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.'))
    {
        return Err(PathError::InvalidComponent { field });
    }
    Ok(())
}

pub(crate) fn validate_hex(
    value: &str,
    field: &'static str,
    min_len: usize,
    max_len: usize,
) -> Result<(), PathError> {
    assert!(min_len > 0);
    assert!(min_len <= max_len);
    if value.len() < min_len
        || value.len() > max_len
        || !value.bytes().all(|byte| byte.is_ascii_hexdigit())
    {
        return Err(PathError::InvalidHex { field });
    }
    Ok(())
}
