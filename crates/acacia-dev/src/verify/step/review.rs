use std::path::{Path, PathBuf};

use crate::process_helpers::step_inventory_path;

use super::super::{
    evidence::{EvidenceArtifact, EvidencePolicy},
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

pub(super) fn qualify(
    policy: &EvidencePolicy,
    stdout: Option<&str>,
    stderr: Option<&str>,
    artifacts: &[EvidenceArtifact<'_>],
    produced_artifacts: usize,
    required_artifacts: usize,
    review_path: Option<&Path>,
) -> (StepOutcome, Option<String>) {
    let qualification = policy.qualify_with_artifacts(
        stdout,
        stderr,
        artifacts,
        produced_artifacts,
        required_artifacts,
    );
    let review = policy.passed_inventory_review(stdout, stderr, artifacts);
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
                    Err(qualification) => (
                        StepOutcome::Failed(format!(
                            "evidence did not qualify: {qualification}; {reason}"
                        )),
                        None,
                    ),
                };
            }
        },
        (Ok(Some(_)), None) | (Ok(None), _) => None,
        (Err(review), _) => {
            return match qualification {
                Ok(_) => (
                    StepOutcome::Failed(format!(
                        "evidence qualified but its passed-inventory review could not be derived: {review}"
                    )),
                    None,
                ),
                Err(qualification) => (
                    StepOutcome::Failed(format!("evidence did not qualify: {qualification}")),
                    None,
                ),
            };
        }
    };
    let review_detail = written_path
        .map(|path| format!("; passed-inventory review: {}", path.display()))
        .unwrap_or_default();
    match qualification {
        Ok(detail) => (
            StepOutcome::Passed,
            Some(format!("{detail}{review_detail}")),
        ),
        Err(reason) => (
            StepOutcome::Failed(format!("evidence did not qualify: {reason}{review_detail}")),
            None,
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::verify::evidence::{CargoTestTarget, LibtestSelection, LibtestSuite};

    const STDOUT: &str = "\
running 1 test
test proves_behavior ... ok

test result: ok. 1 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out
";
    const STDERR: &str = "Running unittests src/lib.rs (/tmp/fixture-0123456789abcdef)\n";

    fn policy(expected_executed: usize) -> EvidencePolicy {
        EvidencePolicy::libtest(
            LibtestSelection::new(None, false, false),
            vec![LibtestSuite::new(
                "fixture",
                CargoTestTarget::Lib,
                vec!["proves_behavior"],
                expected_executed,
            )],
        )
    }

    #[test]
    fn writes_review_for_pass_and_parseable_qualification_failure() {
        let temp = tempfile::tempdir().unwrap();
        let passed_path = temp.path().join("passed.json");
        let (outcome, evidence) = qualify(
            &policy(1),
            Some(STDOUT),
            Some(STDERR),
            &[],
            0,
            0,
            Some(&passed_path),
        );
        assert_eq!(outcome, StepOutcome::Passed);
        assert!(evidence.unwrap().contains(passed_path.to_str().unwrap()));
        let payload = std::fs::read_to_string(&passed_path).unwrap();
        assert!(payload.contains(r#""suite": "fixture:lib""#));
        assert!(payload.contains(r#""passedName": "proves_behavior""#));

        let failed_path = temp.path().join("failed.json");
        let (outcome, evidence) = qualify(
            &policy(2),
            Some(STDOUT),
            Some(STDERR),
            &[],
            0,
            0,
            Some(&failed_path),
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
                1,
            )],
        ));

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

        assert_eq!(report.outcome, StepOutcome::Passed);
        let review = temp.path().join("01-review-step.passed-inventory.json");
        assert!(review.is_file());
        assert!(report.evidence.unwrap().contains(review.to_str().unwrap()));
    }
}
