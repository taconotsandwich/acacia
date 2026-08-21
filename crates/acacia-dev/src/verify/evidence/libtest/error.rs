use std::fmt;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum LibtestError {
    Malformed(String),
    Red(String),
    PolicyMismatch(String),
}

impl LibtestError {
    pub(super) fn malformed(message: impl Into<String>) -> Self {
        Self::Malformed(message.into())
    }

    pub(super) fn red(message: impl Into<String>) -> Self {
        Self::Red(message.into())
    }

    pub(super) fn policy_mismatch(message: impl Into<String>) -> Self {
        Self::PolicyMismatch(message.into())
    }
}

impl fmt::Display for LibtestError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Malformed(message) | Self::Red(message) | Self::PolicyMismatch(message) => {
                formatter.write_str(message)
            }
        }
    }
}

impl std::error::Error for LibtestError {}

#[cfg(test)]
#[path = "../../../tests/verify/evidence/libtest/error/mod.rs"]
mod tests;
