pub const COMMIT_DIGITS: usize = 40;

const _: () = assert!(COMMIT_DIGITS == 40);

#[derive(
    Debug,
    Clone,
    Copy,
    PartialEq,
    Eq,
    PartialOrd,
    Ord,
    Hash,
    diesel::expression::AsExpression,
    diesel::deserialize::FromSqlRow,
)]
#[diesel(sql_type = crate::schema::sql_types::GitCommit)]
pub struct Commit([u8; COMMIT_DIGITS]);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct NotACommit;

impl std::fmt::Display for NotACommit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(formatter, "a commit is {COMMIT_DIGITS} lowercase hex digits")
    }
}

impl std::error::Error for NotACommit {}

impl Commit {
    pub const fn new(text: &str) -> Result<Self, NotACommit> {
        if text.len() != COMMIT_DIGITS {
            return Err(NotACommit);
        }
        let Some(digits) = text.as_bytes().first_chunk::<COMMIT_DIGITS>() else {
            return Err(NotACommit);
        };
        let mut index = 0;
        while index < COMMIT_DIGITS {
            if !matches!(digits[index], b'0'..=b'9' | b'a'..=b'f') {
                return Err(NotACommit);
            }
            index += 1;
        }
        Ok(Self(*digits))
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        #[expect(clippy::expect_used, reason = "a commit's digits are ASCII")]
        std::str::from_utf8(&self.0).expect("a commit's digits are ASCII")
    }
}

impl std::ops::Deref for Commit {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        self.as_str()
    }
}

impl std::fmt::Display for Commit {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(self.as_str())
    }
}

impl std::str::FromStr for Commit {
    type Err = NotACommit;

    fn from_str(text: &str) -> Result<Self, Self::Err> {
        Self::new(text)
    }
}

impl TryFrom<&str> for Commit {
    type Error = NotACommit;

    fn try_from(text: &str) -> Result<Self, Self::Error> {
        Self::new(text)
    }
}

impl TryFrom<String> for Commit {
    type Error = NotACommit;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        Self::new(&text)
    }
}

impl diesel::serialize::ToSql<crate::schema::sql_types::GitCommit, diesel::pg::Pg> for Commit {
    fn to_sql<'bytes>(
        &'bytes self,
        out: &mut diesel::serialize::Output<'bytes, '_, diesel::pg::Pg>,
    ) -> diesel::serialize::Result {
        diesel::serialize::ToSql::<diesel::sql_types::Text, diesel::pg::Pg>::to_sql(
            self.as_str(),
            &mut out.reborrow(),
        )
    }
}

impl diesel::deserialize::FromSql<crate::schema::sql_types::GitCommit, diesel::pg::Pg> for Commit {
    fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
        let text: String =
            diesel::deserialize::FromSql::<diesel::sql_types::Text, diesel::pg::Pg>::from_sql(
                bytes,
            )?;
        Self::new(&text).map_err(|error| format!("a git_commit that {error}").into())
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn accepts_40_lowercase_hex_digits_and_refuses_others() {
        let valid = "0123456789abcdef0123456789abcdef01234567";
        let commit: crate::types::commit::Commit = valid.parse().unwrap();
        assert_eq!(commit.as_str(), valid);
        assert_eq!(&*commit, valid);
        assert_eq!(commit.to_string(), valid);
        assert_eq!(crate::types::commit::Commit::try_from(valid), Ok(commit));
        assert_eq!(crate::types::commit::Commit::try_from(valid.to_owned()), Ok(commit));

        for invalid in [
            "",
            "0123456789abcdef0123456789abcdef0123456",
            "0123456789abcdef0123456789abcdef012345678",
            "0123456789ABCDEF0123456789abcdef01234567",
            "0123456789abcdef0123456789abcdef0123456g",
        ] {
            assert_eq!(
                invalid.parse::<crate::types::commit::Commit>(),
                Err(crate::types::commit::NotACommit),
                "{invalid:?}"
            );
        }
    }
}
