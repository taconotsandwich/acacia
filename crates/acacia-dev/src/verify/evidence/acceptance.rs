use std::path::Path;

use super::{captured_output, AcceptanceArtifact, EvidenceArtifact};
#[cfg(unix)]
use crate::acceptance_partition::{automated_target, parse_document, qualify_outcome};
use crate::cargo_target::HostArtifactTree;

#[cfg(unix)]
use acacia_acceptance::FINAL_MARKER;

pub(super) fn qualify_acceptance_artifact(
    artifact: &AcceptanceArtifact,
    tree: HostArtifactTree<'_>,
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
    require_host_runner(tree, stderr)?;
    qualify_document(
        artifact,
        tree.root,
        evidence.bytes,
        process_success,
        stdout,
        stderr,
    )
}

/// Cargo announces the acceptance executable before it starts it, so the first
/// announcement is cargo's own; later ones come from the scenarios' cargo runs.
fn require_host_runner(tree: HostArtifactTree<'_>, stderr: Option<&str>) -> Result<(), String> {
    let announcement = stderr
        .and_then(|stderr| {
            stderr
                .lines()
                .find_map(|line| line.trim().strip_prefix("Running "))
        })
        .ok_or("acceptance process omitted cargo's test executable announcement")?;
    let executable = announcement
        .rsplit_once(" (")
        .and_then(|(_, executable)| executable.strip_suffix(')'))
        .ok_or_else(|| format!("malformed cargo test executable announcement: {announcement}"))?;
    if tree.holds(executable) {
        Ok(())
    } else {
        Err(format!(
            "acceptance executable `{executable}` was not built for the host in {}",
            tree.host_deps().display()
        ))
    }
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
    let expected = automated_target(artifact.partition.selector())?;
    let envelope = parse_document(path, bytes, expected)?;
    require_exact_marker(
        &captured_output(stdout, stderr)?,
        FINAL_MARKER,
        &envelope.marker(),
    )?;
    qualify_outcome(repository_root, path, &envelope, process_success)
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

#[cfg(test)]
#[path = "../../tests/verify/evidence/acceptance/mod.rs"]
mod tests;
