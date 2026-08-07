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
    use std::sync::LazyLock;

    use super::super::{
        qualify_libtest, qualify_libtest_with_ledger, tolerated_failures::ToleratedFailure,
    };
    use super::LibtestError;
    use crate::verify::evidence::{
        inventory::libtest_passed_digest, CargoTestTarget, LibtestSelection, LibtestSuite,
        LibtestTarget, StepId,
    };

    const STEP_ID: StepId = StepId::new("test.fixture");
    const STDERR: &str = "Running unittests src/lib.rs (/tmp/fixture-deadbeef)\n";
    const PASSING_STDOUT: &str = "\
running 1 test
test proves_behavior ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
";
    const FAILING_STDOUT: &str = "\
running 1 test
test proves_behavior ... FAILED

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
";
    const PARTIALLY_FAILING_STDOUT: &str = "\
running 2 tests
test known_failure ... FAILED
test proves_behavior ... ok

test result: FAILED. 1 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
";
    static EXPECTED_DIGEST: LazyLock<String> =
        LazyLock::new(|| libtest_passed_digest(&["proves_behavior".to_string()]));

    fn target(required_tests: Vec<&'static str>) -> LibtestTarget {
        let expected_executed = required_tests.len();
        LibtestTarget {
            packages: vec!["fixture"],
            selection: LibtestSelection::new(None, false, false),
            required_suites: vec![LibtestSuite::new(
                "fixture",
                CargoTestTarget::Lib,
                required_tests,
                expected_executed,
            )],
        }
    }

    fn pinned_target() -> LibtestTarget {
        let mut target = target(vec!["proves_behavior"]);
        target.required_suites[0] = target.required_suites[0]
            .clone()
            .with_passed_inventory_digest(EXPECTED_DIGEST.as_str());
        target
    }

    fn partially_failing_pinned_target() -> LibtestTarget {
        let mut target = target(vec!["known_failure", "proves_behavior"]);
        target.required_suites[0] = target.required_suites[0]
            .clone()
            .with_passed_inventory_digest(EXPECTED_DIGEST.as_str());
        target
    }

    fn entry(test: &'static str) -> ToleratedFailure {
        ToleratedFailure::new(STEP_ID, "fixture:lib", test)
    }

    #[test]
    fn malformed_stream_has_malformed_kind() {
        let error = qualify_libtest(
            STEP_ID,
            &target(vec!["proves_behavior"]),
            true,
            Some("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"),
            Some(STDERR),
        )
        .expect_err("a summary without a running count must be malformed");

        assert!(matches!(error, LibtestError::Malformed(_)), "{error:?}");
    }

    #[test]
    fn failed_summary_has_red_kind() {
        let error = qualify_libtest(
            STEP_ID,
            &target(vec!["proves_behavior"]),
            false,
            Some(FAILING_STDOUT),
            Some(STDERR),
        )
        .expect_err("a cleanly parsed failing suite must be red");

        assert!(matches!(error, LibtestError::Red(_)), "{error:?}");
    }

    #[test]
    fn listed_failure_is_excluded_from_passed_inventory_and_digest() {
        let detail = qualify_libtest_with_ledger(
            STEP_ID,
            &partially_failing_pinned_target(),
            false,
            Some(PARTIALLY_FAILING_STDOUT),
            Some(STDERR),
            &[entry("known_failure")],
        )
        .expect("the passed-only inventory digest must qualify a listed failure");

        assert!(detail.contains("1 tolerated failure"), "{detail}");
    }

    #[test]
    fn unlisted_failure_precedes_passed_inventory_mismatch() {
        let error = qualify_libtest_with_ledger(
            STEP_ID,
            &pinned_target(),
            false,
            Some(FAILING_STDOUT),
            Some(STDERR),
            &[],
        )
        .expect_err("an unlisted failure must be diagnosed before its inventory digest");

        assert!(matches!(error, LibtestError::Red(_)), "{error:?}");
        assert!(error.to_string().contains("failed without tolerance"));
        assert!(!error.to_string().contains("passed-inventory SHA-256"));
    }

    #[test]
    fn listed_observed_pass_is_rejected_by_policy() {
        let error = qualify_libtest_with_ledger(
            STEP_ID,
            &pinned_target(),
            true,
            Some(PASSING_STDOUT),
            Some(STDERR),
            &[entry("proves_behavior")],
        )
        .expect_err("a passing test must drain its tolerated-failure row");

        assert!(matches!(error, LibtestError::PolicyMismatch(_)));
        assert!(error.to_string().contains("is stale"), "{error}");
    }

    #[test]
    fn listed_undiscovered_test_is_rejected_by_policy() {
        let error = qualify_libtest_with_ledger(
            STEP_ID,
            &pinned_target(),
            true,
            Some(PASSING_STDOUT),
            Some(STDERR),
            &[entry("missing_behavior")],
        )
        .expect_err("an undiscovered test must drain its tolerated-failure row");

        assert!(matches!(error, LibtestError::PolicyMismatch(_)));
        assert!(error.to_string().contains("was not discovered"), "{error}");
    }

    #[test]
    fn failed_summary_reaches_required_name_policy() {
        let stdout = "\
running 1 test
test other_behavior ... FAILED

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
";
        let error = qualify_libtest(
            STEP_ID,
            &target(vec!["required_behavior"]),
            false,
            Some(stdout),
            Some(STDERR),
        )
        .expect_err("an unlisted red suite must still check required names");

        assert!(matches!(error, LibtestError::PolicyMismatch(_)));
        assert!(error.to_string().contains("was not discovered"), "{error}");
    }

    #[test]
    fn fabricated_required_name_precedes_unlisted_failure() {
        let error = qualify_libtest_with_ledger(
            STEP_ID,
            &target(vec!["proves_behavior", "fabricated_behavior"]),
            false,
            Some(PARTIALLY_FAILING_STDOUT),
            Some(STDERR),
            &[],
        )
        .expect_err("a fabricated required name must precede an unlisted failure");

        assert!(matches!(error, LibtestError::PolicyMismatch(_)));
        assert!(
            error
                .to_string()
                .contains("required libtest `fabricated_behavior` was not discovered"),
            "{error}"
        );
        assert!(!error.to_string().contains("failed without tolerance"));
    }

    #[test]
    fn missing_required_name_has_policy_mismatch_kind() {
        let error = qualify_libtest(
            STEP_ID,
            &target(vec!["required_behavior"]),
            true,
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
