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
mod tests {
    use super::super::qualify_libtest;
    use super::LibtestError;
    use crate::verify::evidence::{CargoTestTarget, LibtestSelection, LibtestSuite, LibtestTarget};

    const STDERR: &str = "Running unittests src/lib.rs (/tmp/fixture-deadbeef)\n";
    const PASSING_STDOUT: &str = "\
running 1 test
test proves_behavior ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
";

    fn target(required_tests: Vec<&'static str>) -> LibtestTarget {
        LibtestTarget {
            packages: vec!["fixture"],
            selection: LibtestSelection::new(None, false, false),
            required_suites: vec![LibtestSuite::new(
                "fixture",
                CargoTestTarget::Lib,
                required_tests,
                1,
            )],
        }
    }

    #[test]
    fn malformed_stream_has_malformed_kind() {
        let error = qualify_libtest(
            &target(vec!["proves_behavior"]),
            Some("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"),
            Some(STDERR),
        )
        .expect_err("a summary without a running count must be malformed");

        assert!(matches!(error, LibtestError::Malformed(_)), "{error:?}");
    }

    #[test]
    fn failed_summary_has_red_kind() {
        let stdout = "\
running 1 test
test proves_behavior ... FAILED

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
";
        let error = qualify_libtest(&target(vec!["proves_behavior"]), Some(stdout), Some(STDERR))
            .expect_err("a cleanly parsed failing suite must be red");

        assert!(matches!(error, LibtestError::Red(_)), "{error:?}");
    }

    #[test]
    fn missing_required_name_has_policy_mismatch_kind() {
        let error = qualify_libtest(
            &target(vec!["required_behavior"]),
            Some(PASSING_STDOUT),
            Some(STDERR),
        )
        .expect_err("a passing suite missing a required name must violate policy");

        assert!(
            matches!(error, LibtestError::PolicyMismatch(_)),
            "{error:?}"
        );
    }
}
