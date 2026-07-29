use std::fmt;

use crate::evidence::model::is_canonical_evidence_id;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct ObservationId(String);

impl ObservationId {
    pub fn parse(value: impl Into<String>) -> Result<Self, ObservationIdError> {
        let value = value.into();
        if is_canonical_evidence_id(&value) {
            Ok(Self(value))
        } else {
            Err(ObservationIdError { value })
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for ObservationId {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct ObservationIdError {
    value: String,
}

impl fmt::Display for ObservationIdError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "observation ID `{}` must be canonical lowercase dot/kebab-case",
            self.value
        )
    }
}

impl std::error::Error for ObservationIdError {}
