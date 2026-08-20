
use super::*;

const STEP: StepId = StepId::new("test.fixture");
const SUITE: &str = "fixture:lib";
const TEST: &str = "tests::proves_behavior";

fn entry(test: &'static str) -> ToleratedFailure {
    ToleratedFailure::new(STEP, SUITE, test)
}

fn observed(test: &'static str, status: TestStatus) -> ObservedTest<'static> {
    ObservedTest::new(SUITE, test, status)
}

#[test]
fn production_ledger_is_empty() {
    assert!(TOLERATED_FAILURES.is_empty());
    assert_eq!(reconcile(STEP, []).unwrap(), 0);
}

#[test]
fn listed_observed_failure_is_tolerated() {
    let tolerated =
        reconcile_with(STEP, &[entry(TEST)], [observed(TEST, TestStatus::Failed)]).unwrap();

    assert_eq!(tolerated, 1);
}

#[test]
fn listed_observed_pass_fails_as_stale() {
    let error = reconcile_with(STEP, &[entry(TEST)], [observed(TEST, TestStatus::Passed)])
        .expect_err("a passing test must drain its tolerated-failure row");

    assert!(matches!(error, LibtestError::PolicyMismatch(_)));
    assert!(error.to_string().contains("is stale"), "{error}");
    assert!(error.to_string().contains("passed"), "{error}");
}

#[test]
fn listed_undiscovered_test_fails_as_stale() {
    let error = reconcile_with(STEP, &[entry(TEST)], [])
        .expect_err("an undiscovered test must drain its tolerated-failure row");

    assert!(matches!(error, LibtestError::PolicyMismatch(_)));
    assert!(error.to_string().contains("was not discovered"), "{error}");
}

#[test]
fn unlisted_observed_failure_remains_red() {
    let error = reconcile_with(STEP, &[], [observed(TEST, TestStatus::Failed)])
        .expect_err("an unlisted failure must remain red");

    assert!(matches!(error, LibtestError::Red(_)));
    assert!(error.to_string().contains("without tolerance"), "{error}");
}
