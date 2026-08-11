use std::path::{Path, PathBuf};

use crate::process_helpers::step_inventory_path;

use super::super::{
    evidence::{CompletedProcessEvidence, EvidenceArtifact, EvidenceError, EvidencePolicy, StepId},
    report::StepOutcome,
};
use super::{Step, StepRunConfig};

pub(super) fn prepare(step: &Step, config: &StepRunConfig<'_>) -> Result<Option<PathBuf>, String> {
    if !step.evidence_policy.is_libtest() && !step.evidence_policy.is_dotnet_test() {
        return Ok(None);
    }
    let Some(log_dir) = config.log_dir else {
        return Ok(None);
    };
    let path = step_inventory_path(log_dir, config.index, step.id.as_str());
    match std::fs::remove_file(&path) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "clear passed-inventory review {}: {error}",
                path.display()
            ))
        }
    }
    Ok(Some(path))
}

pub(super) struct QualificationInput<'a> {
    pub(super) step_id: StepId,
    pub(super) repository_root: &'a Path,
    pub(super) process_success: bool,
    pub(super) process_failure: Option<&'a str>,
    pub(super) stdout: Option<&'a str>,
    pub(super) stderr: Option<&'a str>,
    pub(super) artifacts: &'a [EvidenceArtifact<'a>],
    pub(super) produced_artifacts: usize,
    pub(super) required_artifacts: usize,
    pub(super) review_path: Option<&'a Path>,
}

pub(super) fn qualify(
    policy: &EvidencePolicy,
    input: QualificationInput<'_>,
) -> (StepOutcome, Option<String>) {
    let QualificationInput {
        step_id,
        process_success,
        repository_root,
        process_failure,
        stdout,
        stderr,
        artifacts,
        produced_artifacts,
        required_artifacts,
        review_path,
    } = input;
    let completed_process = CompletedProcessEvidence {
        step_id,
        repository_root,
        process_success,
        stdout,
        stderr,
        artifacts,
        produced_artifacts,
        required_artifacts,
    };
    let qualification = policy.qualify_completed_process(completed_process);
    let review = policy.passed_inventory_review(completed_process);
    let written_path = match (review, review_path) {
        (Ok(Some(review)), Some(path)) => match std::fs::write(path, review.contents()) {
            Ok(()) => Some(path),
            Err(error) => {
                let reason = format!(
                    "passed-inventory review could not be written to {}: {error}",
                    path.display()
                );
                return match qualification {
                    Ok(_) => (StepOutcome::Failed(reason), None),
                    Err(qualification) => {
                        let reason = qualification_failure(
                            process_failure,
                            &format!("evidence did not qualify: {qualification}; {reason}"),
                        );
                        (error_outcome(&qualification, reason, process_failure), None)
                    }
                };
            }
        },
        (Ok(Some(_)), None) | (Ok(None), _) => None,
        (Err(review), _) => {
            return match qualification {
                Ok(_) => {
                    let reason = format!(
                        "evidence qualified but its passed-inventory review could not be derived: {review}"
                    );
                    (error_outcome(&review, reason, process_failure), None)
                }
                Err(qualification) => {
                    let reason = qualification_failure(
                        process_failure,
                        &format!("evidence did not qualify: {qualification}"),
                    );
                    (error_outcome(&qualification, reason, process_failure), None)
                }
            };
        }
    };
    let review_detail = written_path
        .map(|path| format!("; passed-inventory review: {}", path.display()))
        .unwrap_or_default();
    finish_qualification(
        qualification,
        process_success,
        process_failure,
        policy.is_libtest(),
        &review_detail,
    )
}

fn finish_qualification(
    qualification: Result<String, EvidenceError>,
    process_success: bool,
    process_failure: Option<&str>,
    qualified_process_failure_allowed: bool,
    review_detail: &str,
) -> (StepOutcome, Option<String>) {
    match qualification {
        Ok(detail) if process_success || qualified_process_failure_allowed => (
            StepOutcome::Passed,
            Some(format!("{detail}{review_detail}")),
        ),
        Ok(detail) => (
            StepOutcome::Failed(format!(
                "{}; canonical acceptance document reports a red outcome",
                process_failure.unwrap_or("process failed")
            )),
            Some(format!("{detail}{review_detail}")),
        ),
        Err(error) => {
            let reason = qualification_failure(
                process_failure,
                &format!("evidence did not qualify: {error}{review_detail}"),
            );
            (error_outcome(&error, reason, process_failure), None)
        }
    }
}

fn error_outcome(
    error: &EvidenceError,
    reason: String,
    process_failure: Option<&str>,
) -> StepOutcome {
    if error.is_malformed_libtest() && process_failure.is_none() {
        StepOutcome::Unreadable(reason)
    } else {
        StepOutcome::Failed(reason)
    }
}

fn qualification_failure(process_failure: Option<&str>, reason: &str) -> String {
    match process_failure {
        Some(process_failure) => format!("{process_failure}; {reason}"),
        None => reason.to_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::evidence::{CargoTestTarget, LibtestSelection, LibtestSuite};

    const STEP_ID: StepId = StepId::new("test.fixture");
    const STDOUT: &str = "\
running 1 test
test proves_behavior ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
";
    const STDERR: &str = "Running unittests src/lib.rs (/tmp/fixture-0123456789abcdef)\n";

    fn policy(passed_inventory: Vec<&'static str>) -> EvidencePolicy {
        EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false),
            vec![
                LibtestSuite::new("fixture", CargoTestTarget::Lib, vec!["proves_behavior"])
                    .with_passed_inventory(passed_inventory),
            ],
        )
    }

    #[test]
    fn malformed_libtest_is_unreadable_while_red_remains_failed() {
        let malformed =
            "test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out\n";
        let (outcome, evidence) = qualify(
            &policy(vec!["proves_behavior"]),
            QualificationInput {
                step_id: STEP_ID,
                repository_root: Path::new("."),
                process_success: true,
                process_failure: None,
                stdout: Some(malformed),
                stderr: Some(STDERR),
                artifacts: &[],
                produced_artifacts: 0,
                required_artifacts: 0,
                review_path: None,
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
            &policy(vec!["proves_behavior"]),
            QualificationInput {
                step_id: STEP_ID,
                repository_root: Path::new("."),
                process_success: false,
                process_failure: Some("exited with status 1"),
                stdout: Some(red),
                stderr: Some(STDERR),
                artifacts: &[],
                produced_artifacts: 0,
                required_artifacts: 0,
                review_path: None,
            },
        );
        assert!(matches!(outcome, StepOutcome::Failed(_)), "{outcome:?}");
        assert!(evidence.is_none());
    }

    #[test]
    fn writes_review_for_pass_and_parseable_qualification_failure() {
        let temp = tempfile::tempdir().unwrap();
        let passed_path = temp.path().join("passed.json");
        let (outcome, evidence) = qualify(
            &policy(vec!["proves_behavior"]),
            QualificationInput {
                step_id: STEP_ID,
                repository_root: Path::new("."),
                process_success: true,
                process_failure: None,
                stdout: Some(STDOUT),
                stderr: Some(STDERR),
                artifacts: &[],
                produced_artifacts: 0,
                required_artifacts: 0,
                review_path: Some(&passed_path),
            },
        );
        assert_eq!(outcome, StepOutcome::Passed);
        assert!(evidence.unwrap().contains(passed_path.to_str().unwrap()));
        let payload = std::fs::read_to_string(&passed_path).unwrap();
        assert!(payload.contains(r#""suite": "fixture:lib""#));
        assert!(payload.contains(r#""passedName": "proves_behavior""#));

        let failed_path = temp.path().join("failed.json");
        let (outcome, evidence) = qualify(
            &policy(vec!["proves_behavior", "never_ran"]),
            QualificationInput {
                step_id: STEP_ID,
                repository_root: Path::new("."),
                process_success: true,
                process_failure: None,
                stdout: Some(STDOUT),
                stderr: Some(STDERR),
                artifacts: &[],
                produced_artifacts: 0,
                required_artifacts: 0,
                review_path: Some(&failed_path),
            },
        );
        let StepOutcome::Failed(reason) = outcome else {
            panic!("expected qualification failure");
        };
        assert!(reason.contains(failed_path.to_str().unwrap()), "{reason}");
        assert!(failed_path.is_file());
        assert!(evidence.is_none());
    }

    #[test]
    fn step_execution_emits_the_review_beside_its_logs() {
        let temp = tempfile::tempdir().unwrap();
        std::fs::create_dir_all(temp.path().join("src")).unwrap();
        std::fs::write(
            temp.path().join("Cargo.toml"),
            "[package]\nname = \"fixture\"\nversion = \"0.1.0\"\nedition = \"2021\"\n",
        )
        .unwrap();
        std::fs::write(
            temp.path().join("src/lib.rs"),
            "#[cfg(test)]\nmod tests {\n    #[test]\n    fn proves_behavior() {}\n}\n",
        )
        .unwrap();
        let step = Step::command(
            "review.step",
            "review step",
            "cargo",
            vec!["test", "-p", "fixture", "--lib"],
        )
        .with_evidence(EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "fixture",
                CargoTestTarget::Lib,
                vec!["tests::proves_behavior"],
            )
            .with_passed_inventory(vec!["tests::proves_behavior"])],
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
        assert_eq!(
            report.outcome,
            StepOutcome::Passed,
            "stdout:\n{stdout}\nstderr:\n{stderr}"
        );
        let review = temp.path().join("01-review-step.passed-inventory.json");
        assert!(review.is_file());
        assert!(report.evidence.unwrap().contains(review.to_str().unwrap()));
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
            vec![LibtestSuite::new(
                "red-fixture",
                CargoTestTarget::Lib,
                vec!["tests::fails_behavior"],
            )],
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
        let review = step_inventory_path(temp.path(), 0, "review.red-step");
        assert!(!review.exists());
    }

    #[test]
    fn qualified_nonzero_libtest_passes_the_step() {
        let (outcome, evidence) = finish_qualification(
            Ok("qualified 1 executed test; 1 tolerated failure".to_string()),
            false,
            Some("exited with status 101"),
            true,
            "",
        );

        assert_eq!(outcome, StepOutcome::Passed);
        assert!(evidence.unwrap().contains("1 tolerated failure"));
    }

    #[test]
    fn consistent_red_acceptance_evidence_is_retained_with_the_process_failure() {
        let (outcome, evidence) = finish_qualification(
            Ok(
                "canonical acceptance artifact `acceptance.ndjson` binding_digest=digest"
                    .to_owned(),
            ),
            false,
            Some("exited with status 1"),
            false,
            "",
        );
        let StepOutcome::Failed(reason) = outcome else {
            panic!("a red acceptance document must fail the step");
        };
        assert!(reason.contains("exited with status 1"), "{reason}");
        assert!(reason.contains("red outcome"), "{reason}");
        assert!(evidence.unwrap().contains("binding_digest=digest"));
    }
}
