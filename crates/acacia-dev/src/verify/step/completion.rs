use std::{collections::BTreeMap, path::Path};

use super::super::{
    artifact::{required_artifacts_unchanged, validate_output_artifact},
    evidence::EvidenceArtifact,
    report::StepOutcome,
    step_support::{read_evidence_artifacts, StepLogFiles},
};
use super::{review, Step};

pub(super) fn assess(
    step: &Step,
    root: &Path,
    process_success: bool,
    process_failure: Option<&str>,
    log_files: Option<&mut StepLogFiles>,
    required_before: &BTreeMap<String, String>,
    review_path: Option<&Path>,
) -> (StepOutcome, Option<String>) {
    if !process_success && !step.evidence_policy.inspects_failed_process() {
        return (
            StepOutcome::Failed(process_failure.unwrap_or("process failed").to_owned()),
            None,
        );
    }
    if let Err(reason) =
        required_artifacts_unchanged(root, &step.required_artifacts, required_before)
    {
        return failed(process_failure, reason);
    }
    let invalid = step
        .produced_artifacts
        .iter()
        .find_map(|artifact| validate_output_artifact(root, artifact).err());
    if let Some(reason) = invalid {
        return failed(
            process_failure,
            format!("declared artifact was not produced: {reason}"),
        );
    }
    let artifacts = match read_evidence_artifacts(root, &step.evidence_artifacts) {
        Ok(artifacts) => artifacts,
        Err(reason) => {
            return failed(
                process_failure,
                format!("declared artifact was not produced: {reason}"),
            )
        }
    };
    let logs = read_logs(log_files);
    match logs {
        Err(reason) => failed(
            process_failure,
            format!("evidence inputs could not be read: {reason}"),
        ),
        Ok((stdout, stderr)) => {
            let artifacts = artifacts
                .iter()
                .map(|(path, bytes)| EvidenceArtifact {
                    path,
                    bytes: bytes.as_slice(),
                })
                .collect::<Vec<_>>();
            review::qualify(
                &step.evidence_policy,
                review::QualificationInput {
                    step_id: step.id,
                    repository_root: root,
                    process_success,
                    process_failure,
                    stdout: stdout.as_deref(),
                    stderr: stderr.as_deref(),
                    artifacts: &artifacts,
                    produced_artifacts: step.produced_artifacts.len(),
                    required_artifacts: step.required_artifacts.len(),
                    review_path,
                },
            )
        }
    }
}

fn read_logs(
    log_files: Option<&mut StepLogFiles>,
) -> Result<(Option<String>, Option<String>), String> {
    match log_files {
        Some(log_files) => log_files.read(),
        None => Ok((None, None)),
    }
}

fn failed(process_failure: Option<&str>, reason: String) -> (StepOutcome, Option<String>) {
    let reason = match process_failure {
        Some(process_failure) => format!("{process_failure}; {reason}"),
        None => reason,
    };
    (StepOutcome::Failed(reason), None)
}
