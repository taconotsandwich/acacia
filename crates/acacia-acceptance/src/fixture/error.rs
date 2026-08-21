use std::fmt;

use super::FixtureIsolationError;

impl fmt::Display for FixtureIsolationError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(&self.message)
    }
}

impl std::error::Error for FixtureIsolationError {}
