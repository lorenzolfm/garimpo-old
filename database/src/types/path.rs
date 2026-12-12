pub const ARTIFACT_RELATIVE_PATH_SIZE_MAX: usize = 1024;

const _: () = assert!(ARTIFACT_RELATIVE_PATH_SIZE_MAX == 1024);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ArtifactRelativePathError {
    Empty,
    TooLong(usize),
    InvalidPath,
}

impl std::fmt::Display for ArtifactRelativePathError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("is empty"),
            Self::TooLong(bytes) => write!(
                formatter,
                "is {bytes} bytes, where the maximum is {ARTIFACT_RELATIVE_PATH_SIZE_MAX}"
            ),
            Self::InvalidPath => formatter.write_str("is not a safe relative path"),
        }
    }
}

impl std::error::Error for ArtifactRelativePathError {}

#[derive(
    Debug,
    Clone,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::ArtifactRelativePath)]
pub struct ArtifactRelativePath(String);

impl ArtifactRelativePath {
    #[must_use]
    pub fn is_valid(text: &str) -> bool {
        if text.len() > ARTIFACT_RELATIVE_PATH_SIZE_MAX {
            return false;
        }
        if text.chars().any(|character| character == '\\' || character.is_control()) {
            return false;
        }
        for segment in text.split('/') {
            if segment.is_empty() || segment == "." || segment == ".." {
                return false;
            }
        }
        true
    }

    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

impl std::ops::Deref for ArtifactRelativePath {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl TryFrom<String> for ArtifactRelativePath {
    type Error = ArtifactRelativePathError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.is_empty() {
            return Err(ArtifactRelativePathError::Empty);
        }
        if text.len() > ARTIFACT_RELATIVE_PATH_SIZE_MAX {
            return Err(ArtifactRelativePathError::TooLong(text.len()));
        }
        if !Self::is_valid(&text) {
            return Err(ArtifactRelativePathError::InvalidPath);
        }
        Ok(Self(text))
    }
}

impl std::str::FromStr for ArtifactRelativePath {
    type Err = ArtifactRelativePathError;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::try_from(text.to_owned())
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::ArtifactRelativePath, diesel::pg::Pg>
    for ArtifactRelativePath
{
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.0.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::ArtifactRelativePath, diesel::pg::Pg>
    for ArtifactRelativePath
{
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::try_from(text)
            .map_err(|error| format!("an artifact_relative_path that {error}").into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn accepts_safe_relative_paths_up_to_1024_bytes() {
        let max = "a".repeat(crate::types::path::ARTIFACT_RELATIVE_PATH_SIZE_MAX);
        for text in [
            "crash-1",
            "projects/elo/crashes/crash-1",
            "projects/elo/a..b/file.txt",
            "projects/.hidden/file",
            "...",
            max.as_str(),
        ] {
            let parsed: crate::types::path::ArtifactRelativePath = text.parse().unwrap();
            assert_eq!(&*parsed, text);
            assert_eq!(parsed.into_string(), text);
        }
    }

    #[test]
    fn refuses_unsafe_or_malformed_paths() {
        let too_long = "a".repeat(crate::types::path::ARTIFACT_RELATIVE_PATH_SIZE_MAX + 1);
        assert!(!crate::types::path::ArtifactRelativePath::is_valid(""));
        assert!(!crate::types::path::ArtifactRelativePath::is_valid(&too_long));
        assert_eq!(
            "".parse::<crate::types::path::ArtifactRelativePath>(),
            Err(crate::types::path::ArtifactRelativePathError::Empty)
        );
        assert_eq!(
            too_long.parse::<crate::types::path::ArtifactRelativePath>(),
            Err(crate::types::path::ArtifactRelativePathError::TooLong(
                crate::types::path::ARTIFACT_RELATIVE_PATH_SIZE_MAX + 1
            ))
        );
        for text in [
            "/etc/passwd",
            "projects/",
            "projects//elo",
            ".",
            "..",
            "./a",
            "a/.",
            "a/./b",
            "../a",
            "a/..",
            "a/../b",
            r"a\b",
            r"a\..\b",
            "a\0b",
            "a\nb",
            "a\rb",
            "a\tb",
            "a\x7fb",
            "a\u{0080}b",
            "a\u{009f}b",
        ] {
            assert_eq!(
                text.parse::<crate::types::path::ArtifactRelativePath>(),
                Err(crate::types::path::ArtifactRelativePathError::InvalidPath),
                "{text:?}"
            );
        }
    }
}
