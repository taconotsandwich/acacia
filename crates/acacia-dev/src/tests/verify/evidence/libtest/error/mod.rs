use super::super::{
    qualify_libtest, qualify_libtest_with_ledger, tolerated_failures::ToleratedFailure,
};
use super::LibtestError;
use crate::cargo_target::HostArtifactTree;
use crate::verify::evidence::{
    CargoTestTarget, LibtestSelection, LibtestSuite, LibtestTarget, StepId,
};
use std::path::Path;

const STEP_ID: StepId = StepId::new("test.fixture");
const STDERR: &str = "Running unittests src/lib.rs (target/debug/deps/fixture-deadbeef)\n";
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
fn target() -> LibtestTarget {
    LibtestTarget {
        runner: crate::verify::evidence::LibtestRunner::Cargo,
        packages: vec!["fixture"],
        selection: LibtestSelection::new(None, false, false),
        required_suites: vec![LibtestSuite::new("fixture", CargoTestTarget::Lib)],
    }
}

fn tree() -> HostArtifactTree<'static> {
    HostArtifactTree {
        root: Path::new("."),
        target_dir: Path::new("./target"),
    }
}

fn pinned_target() -> LibtestTarget {
    target()
}

fn partially_failing_pinned_target() -> LibtestTarget {
    target()
}

fn entry(test: &'static str) -> ToleratedFailure {
    ToleratedFailure::new(STEP_ID, "fixture:lib", test)
}

#[test]
fn malformed_stream_has_malformed_kind() {
    let error = qualify_libtest(
        STEP_ID,
        &target(),
        tree(),
        true,
        Some("test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n"),
        Some(STDERR),
    )
    .expect_err("a summary without a running count must be malformed");

    assert!(matches!(error, LibtestError::Malformed(_)), "{error:?}");
}

#[test]
fn executable_outside_the_host_tree_has_policy_mismatch_kind() {
    let error = qualify_libtest(
        STEP_ID,
        &target(),
        tree(),
        true,
        Some(PASSING_STDOUT),
        Some("Running unittests src/lib.rs (target/aarch64-apple-darwin/debug/deps/fixture-deadbeef)\n"),
    )
    .expect_err("a test executable built for an explicit target must not qualify");

    assert!(
        matches!(error, LibtestError::PolicyMismatch(_)),
        "{error:?}"
    );
    assert!(
        error.to_string().contains("was not built for the host"),
        "{error}"
    );
}

#[test]
fn failed_summary_has_red_kind() {
    let error = qualify_libtest(
        STEP_ID,
        &target(),
        tree(),
        false,
        Some(FAILING_STDOUT),
        Some(STDERR),
    )
    .expect_err("a cleanly parsed failing suite must be red");

    assert!(matches!(error, LibtestError::Red(_)), "{error:?}");
}

#[test]
fn listed_failure_is_tolerated() {
    let detail = qualify_libtest_with_ledger(
        STEP_ID,
        &partially_failing_pinned_target(),
        tree(),
        false,
        Some(PARTIALLY_FAILING_STDOUT),
        Some(STDERR),
        &[entry("known_failure")],
    )
    .expect("the tolerance ledger must qualify a listed failure");

    assert!(detail.contains("1 tolerated failure"), "{detail}");
}

#[test]
fn unlisted_failure_is_red() {
    let error = qualify_libtest_with_ledger(
        STEP_ID,
        &pinned_target(),
        tree(),
        false,
        Some(FAILING_STDOUT),
        Some(STDERR),
        &[],
    )
    .expect_err("an unlisted failure must be diagnosed");

    assert!(matches!(error, LibtestError::Red(_)), "{error:?}");
    assert!(error.to_string().contains("failed without tolerance"));
}

#[test]
fn listed_observed_pass_is_rejected_by_policy() {
    let error = qualify_libtest_with_ledger(
        STEP_ID,
        &pinned_target(),
        tree(),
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
        tree(),
        true,
        Some(PASSING_STDOUT),
        Some(STDERR),
        &[entry("missing_behavior")],
    )
    .expect_err("an undiscovered test must drain its tolerated-failure row");

    assert!(matches!(error, LibtestError::PolicyMismatch(_)));
    assert!(error.to_string().contains("was not discovered"), "{error}");
}
