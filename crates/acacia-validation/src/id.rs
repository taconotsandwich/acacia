use std::{fmt, str::FromStr};

use serde::{Deserialize, Deserializer, Serialize};

macro_rules! canonical_policy_id {
    ($name:ident, $error:ident, $label:literal) => {
        #[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
        #[serde(transparent)]
        pub struct $name(String);

        impl $name {
            pub fn parse(value: impl Into<String>) -> Result<Self, $error> {
                let value = value.into();
                if valid_policy_id(&value) {
                    Ok(Self(value))
                } else {
                    Err($error { value })
                }
            }

            pub fn as_str(&self) -> &str {
                &self.0
            }
        }

        impl fmt::Display for $name {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                formatter.write_str(&self.0)
            }
        }

        impl FromStr for $name {
            type Err = $error;

            fn from_str(value: &str) -> Result<Self, Self::Err> {
                Self::parse(value)
            }
        }

        impl<'de> Deserialize<'de> for $name {
            fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
            where
                D: Deserializer<'de>,
            {
                let value = String::deserialize(deserializer)?;
                Self::parse(value).map_err(serde::de::Error::custom)
            }
        }

        #[derive(Debug, Clone, PartialEq, Eq)]
        pub struct $error {
            value: String,
        }

        impl fmt::Display for $error {
            fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
                write!(
                    formatter,
                    concat!(
                        $label,
                        " ID `{}` must be canonical lowercase dot/kebab-case"
                    ),
                    self.value
                )
            }
        }

        impl std::error::Error for $error {}
    };
}

canonical_policy_id!(OracleId, OracleIdError, "oracle");
canonical_policy_id!(
    NegativeControlId,
    NegativeControlIdError,
    "negative control"
);
canonical_policy_id!(MutationId, MutationIdError, "mutation");

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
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

impl<'de> Deserialize<'de> for RequirementId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(serde::de::Error::custom)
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

#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(transparent)]
pub struct EvidenceDefinitionId(String);

impl EvidenceDefinitionId {
    pub fn parse(value: impl Into<String>) -> Result<Self, EvidenceDefinitionIdError> {
        let value = value.into();
        validate_evidence_definition_id(&value)?;
        Ok(Self(value))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for EvidenceDefinitionId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

impl FromStr for EvidenceDefinitionId {
    type Err = EvidenceDefinitionIdError;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        Self::parse(value)
    }
}

impl<'de> Deserialize<'de> for EvidenceDefinitionId {
    fn deserialize<D>(deserializer: D) -> Result<Self, D::Error>
    where
        D: Deserializer<'de>,
    {
        let value = String::deserialize(deserializer)?;
        Self::parse(value).map_err(serde::de::Error::custom)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EvidenceDefinitionIdError {
    Empty,
    TooFewSegments,
    EmptySegment,
    InvalidSegmentBoundary,
    InvalidCharacter(char),
}

impl fmt::Display for EvidenceDefinitionIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Empty => formatter.write_str("evidence definition id is empty"),
            Self::TooFewSegments => {
                formatter.write_str("evidence definition id must contain at least two segments")
            }
            Self::EmptySegment => {
                formatter.write_str("evidence definition id contains an empty segment")
            }
            Self::InvalidSegmentBoundary => formatter.write_str(
                "evidence definition id segments must begin and end with an ASCII lowercase letter or digit",
            ),
            Self::InvalidCharacter(character) => write!(
                formatter,
                "evidence definition id contains invalid character {character:?}"
            ),
        }
    }
}

impl std::error::Error for EvidenceDefinitionIdError {}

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

fn validate_evidence_definition_id(value: &str) -> Result<(), EvidenceDefinitionIdError> {
    if value.is_empty() {
        return Err(EvidenceDefinitionIdError::Empty);
    }

    let segments = value.split('.').collect::<Vec<_>>();
    if segments.len() < 2 {
        return Err(EvidenceDefinitionIdError::TooFewSegments);
    }

    for segment in segments {
        if segment.is_empty() {
            return Err(EvidenceDefinitionIdError::EmptySegment);
        }
        for character in segment.chars() {
            if !(character.is_ascii_lowercase() || character.is_ascii_digit() || character == '-') {
                return Err(EvidenceDefinitionIdError::InvalidCharacter(character));
            }
        }
        let bytes = segment.as_bytes();
        if !is_lowercase_alphanumeric(bytes[0])
            || !is_lowercase_alphanumeric(bytes[bytes.len() - 1])
        {
            return Err(EvidenceDefinitionIdError::InvalidSegmentBoundary);
        }
    }
    Ok(())
}

fn is_lowercase_alphanumeric(value: u8) -> bool {
    value.is_ascii_lowercase() || value.is_ascii_digit()
}

fn valid_policy_id(value: &str) -> bool {
    value.as_bytes().first().is_some_and(u8::is_ascii_lowercase)
        && value.split(['.', '-']).all(|part| {
            !part.is_empty()
                && part
                    .bytes()
                    .all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit())
        })
}
