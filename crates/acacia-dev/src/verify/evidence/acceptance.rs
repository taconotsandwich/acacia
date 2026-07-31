use std::path::Path;

use super::{captured_output, AcceptanceArtifact, EvidenceArtifact};

#[cfg(unix)]
use acacia_acceptance::{
    qualify_published_acceptance_report, AcceptanceEnvironment, AutomatedEvidenceEnvelope,
    AutomationMode, ExecutionTarget, PlatformTarget, FINAL_MARKER,
};

pub(super) fn qualify_acceptance_artifact(
    artifact: &AcceptanceArtifact,
    repository_root: &Path,
    process_success: bool,
    stdout: Option<&str>,
    stderr: Option<&str>,
    evidence_artifacts: &[EvidenceArtifact<'_>],
) -> Result<String, String> {
    let [evidence] = evidence_artifacts else {
        return Err(format!(
            "acceptance evidence requires one canonical artifact `{}`; found {}",
            artifact.path,
            evidence_artifacts.len()
        ));
    };
    if evidence.path != artifact.path {
        return Err(format!(
            "acceptance evidence expected artifact `{}`; found `{}`",
            artifact.path, evidence.path
        ));
    }
    qualify_document(
        artifact,
        repository_root,
        evidence.bytes,
        process_success,
        stdout,
        stderr,
    )
}

#[cfg(unix)]
fn qualify_document(
    artifact: &AcceptanceArtifact,
    repository_root: &Path,
    bytes: &[u8],
    process_success: bool,
    stdout: Option<&str>,
    stderr: Option<&str>,
) -> Result<String, String> {
    let path = artifact.path;
    let envelope = AutomatedEvidenceEnvelope::parse(bytes)
        .map_err(|error| format!("canonical acceptance artifact `{path}` is invalid: {error}"))?;
    let expected = expected_target(artifact.partition);
    if envelope.target() != expected {
        return Err(format!(
            "canonical acceptance artifact `{path}` targets {}; expected {expected}",
            envelope.target()
        ));
    }
    require_exact_marker(
        &captured_output(stdout, stderr)?,
        FINAL_MARKER,
        &envelope.marker(),
    )?;
    require_matching_outcomes(process_success, envelope.is_success())?;
    let qualification = qualify_published_acceptance_report(repository_root, &envelope, path)
        .map_err(|error| {
            format!("canonical acceptance artifact `{path}` failed live qualification: {error}")
        })?;
    if qualification.qualifies_scope() != envelope.is_success() {
        return Err(format!(
            "canonical acceptance artifact `{path}` success={} disagrees with live formal qualification success={}",
            envelope.is_success(),
            qualification.qualifies_scope()
        ));
    }
    Ok(format!(
        "canonical acceptance artifact `{path}` binding_digest={}",
        envelope.binding_digest()
    ))
}

#[cfg(not(unix))]
fn qualify_document(
    _artifact: &AcceptanceArtifact,
    _repository_root: &Path,
    _bytes: &[u8],
    _process_success: bool,
    _stdout: Option<&str>,
    _stderr: Option<&str>,
) -> Result<String, String> {
    Err("canonical acceptance artifact inspection is supported only on Unix hosts".to_owned())
}

#[cfg(unix)]
fn expected_target(partition: super::AcceptancePartition) -> ExecutionTarget {
    use super::AcceptancePartition;

    let automation = AutomationMode::Automated;
    match partition {
        AcceptancePartition::Headless => {
            ExecutionTarget::new(automation, AcceptanceEnvironment::Headless)
        }
        AcceptancePartition::Editor => {
            ExecutionTarget::new(automation, AcceptanceEnvironment::Editor)
        }
        AcceptancePartition::Gpu => ExecutionTarget::new(automation, AcceptanceEnvironment::Gpu),
        AcceptancePartition::Managed => {
            ExecutionTarget::new(automation, AcceptanceEnvironment::Managed)
        }
        AcceptancePartition::Network => {
            ExecutionTarget::new(automation, AcceptanceEnvironment::Network)
        }
        AcceptancePartition::AndroidArm64 => {
            ExecutionTarget::for_platform(automation, PlatformTarget::AndroidArm64)
        }
        AcceptancePartition::WebWasm32 => {
            ExecutionTarget::for_platform(automation, PlatformTarget::WebWasm32)
        }
        AcceptancePartition::Windows => {
            ExecutionTarget::for_platform(automation, PlatformTarget::Windows)
        }
        AcceptancePartition::Ios => ExecutionTarget::for_platform(automation, PlatformTarget::Ios),
        AcceptancePartition::Android => {
            ExecutionTarget::for_platform(automation, PlatformTarget::Android)
        }
    }
}

fn require_exact_marker(output: &str, prefix: &str, marker: &str) -> Result<(), String> {
    let candidates = output
        .lines()
        .filter(|line| line.starts_with(prefix))
        .collect::<Vec<_>>();
    match candidates.as_slice() {
        [candidate] if *candidate == marker => Ok(()),
        [] => Err(format!(
            "acceptance process omitted exact document marker {marker:?}"
        )),
        [candidate] => Err(format!(
            "acceptance process emitted final marker {candidate:?}; expected exact document marker {marker:?}"
        )),
        _ => Err(format!(
            "acceptance process emitted {} final-marker lines; expected exactly one exact document marker {marker:?}",
            candidates.len()
        )),
    }
}

fn require_matching_outcomes(process_success: bool, document_success: bool) -> Result<(), String> {
    if process_success == document_success {
        Ok(())
    } else {
        Err(format!(
            "acceptance process success={process_success} disagrees with canonical document success={document_success}"
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::{
        captured_output, qualify_acceptance_artifact, require_exact_marker,
        require_matching_outcomes, AcceptanceArtifact, EvidenceArtifact, Path,
    };

    #[test]
    fn exact_document_marker_is_required_once_across_captured_output() {
        let prefix = "ACACIA_ACCEPTANCE_FINAL_V1";
        let marker = "ACACIA_ACCEPTANCE_FINAL_V1 selected=1";
        assert!(require_exact_marker(&format!("setup\n{marker}\n"), prefix, marker).is_ok());

        for output in [
            "setup only\n".to_owned(),
            format!("{marker} changed\n"),
            format!(" {marker}\n"),
        ] {
            assert!(require_exact_marker(&output, prefix, marker).is_err());
        }

        for output in [
            format!("{marker}\n{marker}\n"),
            format!("{marker}\n{marker} changed\n"),
        ] {
            let duplicate = require_exact_marker(&output, prefix, marker).unwrap_err();
            assert!(duplicate.contains("2 final-marker lines"), "{duplicate}");
        }
    }

    #[test]
    fn process_and_document_success_must_match() {
        assert!(require_matching_outcomes(true, true).is_ok());
        assert!(require_matching_outcomes(false, false).is_ok());
        for (process, document) in [(true, false), (false, true)] {
            let error = require_matching_outcomes(process, document).unwrap_err();
            assert!(error.contains("disagrees"), "{error}");
        }
    }

    #[test]
    fn stdout_and_stderr_marker_lines_cannot_merge() {
        let output = captured_output(
            Some("stdout without trailing newline"),
            Some("ACACIA_ACCEPTANCE_FINAL_V1 selected=1"),
        )
        .unwrap();
        assert_eq!(
            output.lines().collect::<Vec<_>>(),
            [
                "stdout without trailing newline",
                "ACACIA_ACCEPTANCE_FINAL_V1 selected=1"
            ]
        );
    }

    #[cfg(unix)]
    #[test]
    fn malformed_or_noncanonical_artifact_cannot_reach_marker_qualification() {
        let policy = AcceptanceArtifact {
            path: "acceptance.ndjson",
            partition: super::super::AcceptancePartition::Headless,
        };
        for bytes in [
            b"not NDJSON".as_slice(),
            b"{\"schema\":\"invented\"}\r\n".as_slice(),
        ] {
            let error = qualify_acceptance_artifact(
                &policy,
                Path::new("."),
                true,
                Some("ACACIA_ACCEPTANCE_FINAL_V1 invented"),
                Some(""),
                &[EvidenceArtifact {
                    path: "acceptance.ndjson",
                    bytes,
                }],
            )
            .unwrap_err();
            assert!(
                error.contains("canonical acceptance artifact `acceptance.ndjson` is invalid"),
                "{error}"
            );
        }
    }
}
