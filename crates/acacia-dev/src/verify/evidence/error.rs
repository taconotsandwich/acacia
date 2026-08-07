use std::fmt;

use super::libtest::error::LibtestError;

#[derive(Debug, Eq, PartialEq)]
pub(crate) enum EvidenceError {
    Libtest(LibtestError),
    Other(String),
}

impl EvidenceError {
    pub(crate) fn is_malformed_libtest(&self) -> bool {
        matches!(self, Self::Libtest(LibtestError::Malformed(_)))
    }
}

impl fmt::Display for EvidenceError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Libtest(error) => error.fmt(formatter),
            Self::Other(message) => formatter.write_str(message),
        }
    }
}

impl std::error::Error for EvidenceError {}

impl From<LibtestError> for EvidenceError {
    fn from(error: LibtestError) -> Self {
        Self::Libtest(error)
    }
}

impl From<String> for EvidenceError {
    fn from(message: String) -> Self {
        Self::Other(message)
    }
}
