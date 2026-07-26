use std::{fmt, str::FromStr};

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct RequirementId(String);

impl RequirementId {
    pub fn parse(value: impl Into<String>) -> Result<Self, RequirementIdError> {
        let value = value.into();
        validate_requirement_id(&value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for RequirementId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for RequirementId {
    type Err = RequirementIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RequirementIdError {
    Empty,
    TooFewSegments,
    EmptySegment,
    InvalidSegmentBoundary,
    InvalidCharacter(char),
}

impl fmt::Display for RequirementIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("requirement id is empty"),
            Self::TooFewSegments => {
                formatter.write_str("requirement id must contain at least three segments")
            }
            Self::EmptySegment => formatter.write_str("requirement id contains an empty segment"),
            Self::InvalidSegmentBoundary => formatter.write_str(
                "requirement id segments must begin and end with an ASCII lowercase letter or digit",
            ),
            Self::InvalidCharacter(character) => write!(
                formatter,
                "requirement id contains invalid character {character:?}"
            ),
        }
    }
}

impl std::error::Error for RequirementIdError {}

fn validate_requirement_id(value: &str) -> Result<(), RequirementIdError> {
    if value.is_empty() {
        return Err(RequirementIdError::Empty);
    }

    let segments = value.split('.').collect::<Vec<_>>();
    if segments.len() < 3 {
        return Err(RequirementIdError::TooFewSegments);
    }

    for segment in segments {
        if segment.is_empty() {
            return Err(RequirementIdError::EmptySegment);
        }

        for character in segment.chars() {
            if !(character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-') {
                return Err(RequirementIdError::InvalidCharacter(character));
            }
        }

        let bytes = segment.as_bytes();
        if !is_lowercase_alphanumeric(bytes[0])
            || !is_lowercase_alphanumeric(bytes[bytes.len() - 1])
        {
            return Err(RequirementIdError::InvalidSegmentBoundary);
        }
    }

    Ok(())
}

fn is_lowercase_alphanumeric(value: u8) -> bool {
    value.is_ascii_lowercase() || value.is_ascii_digit()
}
