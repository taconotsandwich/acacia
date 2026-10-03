use std::path::Path;

use super::super::{
    evidence::{CompletedProcessEvidence, EvidenceArtifact, EvidenceError, EvidencePolicy, StepId},
    report::StepOutcome,
};

pub(super) struct QualificationInput<'a> {
    pub(super) step_id: StepId,
    pub(super) repository_root: &'a Path,
    pub(super) target_directory: &'a Path,
    pub(super) process_success: bool,
    pub(super) process_failure: Option<&'a str>,
    pub(super) stdout: Option<&'a str>,
    pub(super) stderr: Option<&'a str>,
    pub(super) artifacts: &'a [EvidenceArtifact<'a>],
    pub(super) produced_artifacts: usize,
    pub(super) required_artifacts: usize,
}

pub(super) fn qualify(
    policy: &EvidencePolicy,
    input: QualificationInput<'_>,
) -> (StepOutcome, Option<String>) {
    let QualificationInput {
        step_id,
        process_success,
        repository_root,
        target_directory,
        process_failure,
        stdout,
        stderr,
        artifacts,
        produced_artifacts,
        required_artifacts,
    } = input;
    let completed_process = CompletedProcessEvidence {
        step_id,
        repository_root,
        target_directory,
        process_success,
        stdout,
        stderr,
        artifacts,
        produced_artifacts,
        required_artifacts,
    };
    finish_qualification(
        policy.qualify_completed_process(completed_process),
        process_success,
        process_failure,
        policy.is_libtest(),
    )
}

fn finish_qualification(
    qualification: Result<String, EvidenceError>,
    process_success: bool,
    process_failure: Option<&str>,
    qualified_process_failure_allowed: bool,
) -> (StepOutcome, Option<String>) {
    match qualification {
        Ok(detail) if process_success || qualified_process_failure_allowed => {
            (StepOutcome::Passed, Some(detail))
        }
        Ok(detail) => (
            StepOutcome::Failed(format!(
                "{}; canonical acceptance document reports a red outcome",
                process_failure.unwrap_or("process failed")
            )),
            Some(detail),
        ),
        Err(error) => {
            let reason = qualification_failure(
                process_failure,
                &format!("evidence did not qualify: {error}"),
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
