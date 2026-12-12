pub const SLUG_SIZE_MAX: usize = 64;

const _: () = assert!(SLUG_SIZE_MAX == 64);

const fn is_ascii_slug_char(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit()
}

const fn is_valid_words(text: &str, allow_underscore: bool) -> bool {
    let bytes = text.as_bytes();
    if bytes.len() > SLUG_SIZE_MAX {
        return false;
    }
    let mut index = 0;
    let mut expect_word = true;
    while index < bytes.len() {
        let byte = bytes[index];
        if is_ascii_slug_char(byte) {
            expect_word = false;
        } else if !expect_word && (byte == b'-' || (allow_underscore && byte == b'_')) {
            expect_word = true;
        } else {
            return false;
        }
        index += 1;
    }
    !expect_word
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SlugError {
    Empty,
    TooLong(usize),
    InvalidFormat,
}

impl std::fmt::Display for SlugError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Empty => formatter.write_str("is empty"),
            Self::TooLong(bytes) => {
                write!(formatter, "is {bytes} bytes, where the maximum is {SLUG_SIZE_MAX}")
            },
            Self::InvalidFormat => formatter.write_str("has invalid characters or separators"),
        }
    }
}

impl std::error::Error for SlugError {}

macro_rules! slug_domain {
    (
        $name:ident as $domain:literal over $sql:ident,
        allow_underscore: $allow_underscore:literal
    ) => {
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
        #[diesel(sql_type = crate::schema::sql_types::$sql)]
        pub struct $name(String);

        impl $name {
            #[must_use]
            pub const fn is_valid(text: &str) -> bool {
                is_valid_words(text, $allow_underscore)
            }

            #[must_use]
            pub fn into_string(self) -> String {
                self.0
            }
        }

        impl std::ops::Deref for $name {
            type Target = str;

            fn deref(&self) -> &Self::Target {
                &self.0
            }
        }

        impl TryFrom<String> for $name {
            type Error = SlugError;

            fn try_from(text: String) -> Result<Self, Self::Error> {
                if text.is_empty() {
                    return Err(SlugError::Empty);
                }
                if text.len() > SLUG_SIZE_MAX {
                    return Err(SlugError::TooLong(text.len()));
                }
                if !Self::is_valid(&text) {
                    return Err(SlugError::InvalidFormat);
                }
                Ok(Self(text))
            }
        }

        impl std::str::FromStr for $name {
            type Err = SlugError;

            fn from_str(text: &str) -> Result<Self, Self::Err> {
                Self::try_from(text.to_owned())
            }
        }

        impl diesel::serialize::ToSql<crate::schema::sql_types::$sql, diesel::pg::Pg> for $name {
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

        impl diesel::deserialize::FromSql<crate::schema::sql_types::$sql, diesel::pg::Pg>
            for $name
        {
            fn from_sql(bytes: diesel::pg::PgValue<'_>) -> diesel::deserialize::Result<Self> {
                let text: String = diesel::deserialize::FromSql::<
                    diesel::sql_types::Text,
                    diesel::pg::Pg,
                >::from_sql(bytes)?;
                Self::try_from(text)
                    .map_err(|error| format!(concat!("a ", $domain, " that {}"), error).into())
            }
        }
    };
}

slug_domain!(ProjectSlug as "project_slug" over ProjectSlug, allow_underscore: false);
slug_domain!(CapacityUnit as "capacity_unit" over CapacityUnit, allow_underscore: false);
slug_domain!(TargetName as "target_name" over TargetName, allow_underscore: true);

#[cfg(test)]
mod tests {
    #[test]
    fn project_slug_and_capacity_unit_accept_kebab_case_up_to_64_bytes() {
        let max = "a".repeat(crate::types::slug::SLUG_SIZE_MAX);
        for text in ["a", "0", "elo", "homelab-2-slot-1", max.as_str()] {
            let slug: crate::types::slug::ProjectSlug = text.parse().unwrap();
            assert_eq!(&*slug, text);
            assert_eq!(slug.into_string(), text);

            let unit: crate::types::slug::CapacityUnit = text.parse().unwrap();
            assert_eq!(&*unit, text);
            assert_eq!(unit.into_string(), text);
        }
    }

    #[test]
    fn project_slug_and_capacity_unit_refuse_invalid_inputs() {
        let too_long = "a".repeat(crate::types::slug::SLUG_SIZE_MAX + 1);
        assert!(!crate::types::slug::ProjectSlug::is_valid(""));
        assert!(!crate::types::slug::ProjectSlug::is_valid(&too_long));
        assert_eq!(
            "".parse::<crate::types::slug::ProjectSlug>(),
            Err(crate::types::slug::SlugError::Empty)
        );
        assert_eq!(
            too_long.parse::<crate::types::slug::ProjectSlug>(),
            Err(crate::types::slug::SlugError::TooLong(crate::types::slug::SLUG_SIZE_MAX + 1))
        );
        assert_eq!(
            "".parse::<crate::types::slug::CapacityUnit>(),
            Err(crate::types::slug::SlugError::Empty)
        );
        assert_eq!(
            too_long.parse::<crate::types::slug::CapacityUnit>(),
            Err(crate::types::slug::SlugError::TooLong(crate::types::slug::SLUG_SIZE_MAX + 1))
        );
        for text in ["-a", "a-", "a--b", "a_b", "A", "a b", "a.b", "a\0b", "a\n", "é"] {
            assert_eq!(
                text.parse::<crate::types::slug::ProjectSlug>(),
                Err(crate::types::slug::SlugError::InvalidFormat),
                "{text:?}"
            );
            assert_eq!(
                text.parse::<crate::types::slug::CapacityUnit>(),
                Err(crate::types::slug::SlugError::InvalidFormat),
                "{text:?}"
            );
        }
    }

    #[test]
    fn target_name_accepts_kebab_and_snake_case_up_to_64_bytes() {
        let max = "a".repeat(crate::types::slug::SLUG_SIZE_MAX);
        for text in ["a", "machines", "compact_size", "mutation-suite", "a_b-c1", max.as_str()] {
            let parsed: crate::types::slug::TargetName = text.parse().unwrap();
            assert_eq!(&*parsed, text);
            assert_eq!(parsed.into_string(), text);
        }
    }

    #[test]
    fn target_name_refuses_invalid_inputs() {
        let too_long = "a".repeat(crate::types::slug::SLUG_SIZE_MAX + 1);
        assert_eq!(
            "".parse::<crate::types::slug::TargetName>(),
            Err(crate::types::slug::SlugError::Empty)
        );
        assert_eq!(
            too_long.parse::<crate::types::slug::TargetName>(),
            Err(crate::types::slug::SlugError::TooLong(crate::types::slug::SLUG_SIZE_MAX + 1))
        );
        for text in
            ["_a", "a_", "-a", "a-", "a__b", "a--b", "a_-b", "a-_b", "A", "a b", "a.b", "a\n", "é"]
        {
            assert_eq!(
                text.parse::<crate::types::slug::TargetName>(),
                Err(crate::types::slug::SlugError::InvalidFormat),
                "{text:?}"
            );
        }
    }
}
