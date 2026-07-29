use std::fmt;

use crate::evidence::model::is_canonical_evidence_id;

#[derive(Clone, Debug, Eq, Hash, Ord, PartialEq, PartialOrd)]
pub struct HarnessContractCode(String);

impl HarnessContractCode {
    pub fn parse(value: impl Into<String>) -> Result<Self, HarnessContractCodeError> {
        let value = value.into();
        if is_canonical_evidence_id(&value) {
            Ok(Self(value))
        } else {
            Err(HarnessContractCodeError { value })
        }
    }

    #[must_use]
    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for HarnessContractCode {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.0)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct HarnessContractCodeError {
    value: String,
}

impl fmt::Display for HarnessContractCodeError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            formatter,
            "harness contract code `{}` must be canonical lowercase dot/kebab-case",
            self.value
        )
    }
}

impl std::error::Error for HarnessContractCodeError {}
