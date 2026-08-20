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
#[path = "../../tests/verify/step/review/mod.rs"]
mod tests;
