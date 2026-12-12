#[derive(Debug, Clone, PartialEq)]
pub struct NonEmptyText(String);

impl std::ops::Deref for NonEmptyText {
    type Target = str;

    fn deref(&self) -> &Self::Target {
        &self.0
    }
}

impl NonEmptyText {
    #[must_use]
    pub fn into_string(self) -> String {
        self.0
    }
}

#[derive(Debug, PartialEq)]
pub enum NonEmptyTextError {
    Empty,
    HasNul,
}

impl std::fmt::Display for NonEmptyTextError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.write_str(match self {
            Self::Empty => "is empty",
            Self::HasNul => "holds a NUL character",
        })
    }
}

impl std::error::Error for NonEmptyTextError {}

impl TryFrom<String> for NonEmptyText {
    type Error = NonEmptyTextError;

    fn try_from(text: String) -> Result<Self, Self::Error> {
        if text.is_empty() {
            return Err(NonEmptyTextError::Empty);
        }
        if text.contains('\0') {
            return Err(NonEmptyTextError::HasNul);
        }
        Ok(Self(text))
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn takes_text_with_a_character_and_no_nul() {
        for text in ["a", " ", "\u{1}", "a note"] {
            let taken = crate::types::text::NonEmptyText::try_from(text.to_owned()).unwrap();

            assert_eq!(&*taken, text);
            assert_eq!(taken.into_string(), text);
        }
    }

    #[test]
    fn refuses_empty_text_and_a_nul_anywhere() {
        let refused =
            |text: &str| crate::types::text::NonEmptyText::try_from(text.to_owned()).unwrap_err();

        assert_eq!(refused(""), crate::types::text::NonEmptyTextError::Empty);
        for text in ["\0", "\0a", "a\0", "a\0b"] {
            assert_eq!(refused(text), crate::types::text::NonEmptyTextError::HasNul, "{text:?}");
        }
    }
}
