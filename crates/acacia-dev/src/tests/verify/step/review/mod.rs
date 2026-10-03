use super::*;
use crate::cargo_target::CargoTestTarget;
use crate::verify::evidence::{LibtestSelection, LibtestSuite};
use crate::verify::step::{Step, StepRunConfig};

const STEP_ID: StepId = StepId::new("test.fixture");
const STDERR: &str = "Running unittests src/lib.rs (target/debug/deps/fixture-0123456789abcdef)\n";

fn policy() -> EvidencePolicy {
    EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new("fixture", CargoTestTarget::Lib)],
    )
}

#[test]
fn malformed_libtest_is_unreadable_while_red_remains_failed() {
    let malformed = "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
    let (outcome, evidence) = qualify(
        &policy(),
        QualificationInput {
            step_id: STEP_ID,
            repository_root: Path::new("."),
            target_directory: Path::new("./target"),
            process_success: true,
            process_failure: None,
            stdout: Some(malformed),
            stderr: Some(STDERR),
            artifacts: &[],
            produced_artifacts: 0,
            required_artifacts: 0,
        },
    );
    let StepOutcome::Unreadable(reason) = outcome else {
        panic!("malformed libtest output must be unreadable");
    };
    assert!(
        reason.contains("result summary has no running count"),
        "{reason}"
    );
    assert!(evidence.is_none());

    let red = "\
running 1 test
test proves_behavior ... FAILED

test result: FAILED. 0 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out
";
    let (outcome, evidence) = qualify(
        &policy(),
        QualificationInput {
            step_id: STEP_ID,
            repository_root: Path::new("."),
            target_directory: Path::new("./target"),
            process_success: false,
            process_failure: Some("exited with status 1"),
            stdout: Some(red),
            stderr: Some(STDERR),
            artifacts: &[],
            produced_artifacts: 0,
            required_artifacts: 0,
        },
    );
    assert!(matches!(outcome, StepOutcome::Failed(_)), "{outcome:?}");
    assert!(evidence.is_none());
}

#[test]
fn empty_tolerated_failure_ledger_keeps_a_red_step_failed() {
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("src")).unwrap();
    std::fs::write(
        temp.path().join("Cargo.toml"),
        "[package]\nname = \"red-fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
    )
    .unwrap();
    std::fs::write(
            temp.path().join("src/lib.rs"),
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn fails_behavior() { panic!(\"expected failure\"); }\n}\n",
        )
        .unwrap();
    let step = Step::command(
        "review.red-step",
        "red review step",
        "cargo",
        vec!["test", "-p", "red-fixture", "--lib"],
    )
    .with_evidence(EvidencePolicy::libtest(
        LibtestSelection::new(None, false, false),
        vec![LibtestSuite::new("red-fixture", CargoTestTarget::Lib)],
    ))
    .with_workspace_env("CARGO_TARGET_DIR", "target");

    let report = step
        .run(
            temp.path(),
            &StepRunConfig {
                index: 0,
                timeout: std::time::Duration::from_secs(30),
                log_dir: Some(temp.path()),
            },
        )
        .unwrap();

    let stdout = report
        .stdout_log
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let stderr = report
        .stderr_log
        .as_ref()
        .and_then(|path| std::fs::read_to_string(path).ok())
        .unwrap_or_default();
    let StepOutcome::Failed(reason) = report.outcome else {
        panic!("an unlisted failing test must keep the step red");
    };
    assert!(
        reason.contains("without tolerance"),
        "{reason}\nstdout:\n{stdout}\nstderr:\n{stderr}"
    );
    assert!(report.evidence.is_none());
}

#[test]
fn qualified_nonzero_libtest_passes_the_step() {
    let (outcome, evidence) = finish_qualification(
        Ok("qualified 1 executed test; 1 tolerated failure".to_string()),
        false,
        Some("exited with status 101"),
        true,
    );

    assert_eq!(outcome, StepOutcome::Passed);
    assert!(evidence.unwrap().contains("1 tolerated failure"));
}

#[test]
fn consistent_red_acceptance_evidence_is_retained_with_the_process_failure() {
    let (outcome, evidence) = finish_qualification(
        Ok("canonical acceptance artifact `acceptance.ndjson` binding_digest=digest".to_owned()),
        false,
        Some("exited with status 1"),
        false,
    );
    let StepOutcome::Failed(reason) = outcome else {
        panic!("a red acceptance document must fail the step");
    };
    assert!(reason.contains("exited with status 1"), "{reason}");
    assert!(reason.contains("red outcome"), "{reason}");
    assert!(evidence.unwrap().contains("binding_digest=digest"));
}
