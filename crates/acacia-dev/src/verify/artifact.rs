use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
};

use super::cache::file_digest;
use crate::workspace_artifacts::{
    resolve_workspace_path, validate_artifact_content, validate_artifact_metadata,
    validate_workspace_relative_path, ArtifactKind,
};

mod retained_file;

pub(crate) use retained_file::RetainedFile;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct WorkspaceArtifact {
    pub(crate) path: &'static str,
    pub(crate) kind: ArtifactKind,
}

pub(crate) fn validate_artifact_declarations(
    produced: &[WorkspaceArtifact],
    evidence: &[WorkspaceArtifact],
    required: &[WorkspaceArtifact],
) -> Result<(), String> {
    let mut roles_by_path = BTreeMap::new();
    for (role, artifacts) in [
        ("produced", produced),
        ("evidence", evidence),
        ("required", required),
    ] {
        for artifact in artifacts {
            validate_workspace_relative_path(artifact.path)
                .map_err(|reason| format!("{role} artifact `{}`: {reason}", artifact.path))?;
            let portable_key = artifact.path.to_ascii_lowercase();
            if let Some((previous_role, previous_path)) =
                roles_by_path.insert(portable_key, (role, artifact.path))
            {
                if previous_role == role {
                    return Err(format!(
                        "duplicate {role} artifact paths `{previous_path}` and `{}`",
                        artifact.path,
                    ));
                }
                return Err(format!(
                    "artifact paths `{previous_path}` and `{}` identify the same portable workspace path and are declared as both {previous_role} and {role}",
                    artifact.path,
                ));
            }
        }
    }
    Ok(())
}

pub(crate) fn validate_artifact(
    root: &Path,
    artifact: &WorkspaceArtifact,
) -> Result<PathBuf, String> {
    validate_artifact_content(root, artifact.path, artifact.kind, false)
}

pub(crate) fn read_output_artifact(
    root: &Path,
    artifact: &WorkspaceArtifact,
) -> Result<Vec<u8>, String> {
    let mut retained = RetainedFile::open_workspace(root, artifact.path)?;
    let metadata = retained.metadata("evidence artifact")?;
    validate_artifact_metadata(retained.path(), &metadata, artifact.kind, true)?;
    retained.read_stable("evidence artifact")
}

pub(crate) fn snapshot_artifact_digests(
    root: &Path,
    artifacts: &[WorkspaceArtifact],
) -> Result<BTreeMap<String, String>, String> {
    let mut digests = BTreeMap::new();
    for artifact in artifacts {
        let path = validate_artifact(root, artifact)?;
        let digest = file_digest(root, &path)
            .ok_or_else(|| format!("could not digest {}", path.display()))?;
        digests.insert(format!("{:?}:{}", artifact.kind, artifact.path), digest);
    }
    Ok(digests)
}

pub(crate) fn required_artifacts_unchanged(
    root: &Path,
    artifacts: &[WorkspaceArtifact],
    before: &BTreeMap<String, String>,
) -> Result<(), String> {
    let after = snapshot_artifact_digests(root, artifacts)
        .map_err(|reason| format!("required artifact changed during execution: {reason}"))?;
    if after == *before {
        Ok(())
    } else {
        Err("required artifact changed during execution".to_owned())
    }
}

pub(crate) fn clear_produced_artifacts(
    root: &Path,
    artifacts: &[WorkspaceArtifact],
) -> Result<(), String> {
    for artifact in artifacts {
        let path = resolve_workspace_path(root, artifact.path)?;
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) if metadata.is_file() || metadata.file_type().is_symlink() => {
                std::fs::remove_file(&path).map_err(|error| {
                    format!("remove stale artifact {}: {error}", path.display())
                })?;
            }
            Ok(_) => {
                return Err(format!(
                    "declared artifact path is not a file: {}",
                    path.display()
                ));
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => {
                return Err(format!("inspect artifact {}: {error}", path.display()));
            }
        }
    }
    Ok(())
}

pub(crate) fn prepare_artifact_parents(
    root: &Path,
    artifacts: &[WorkspaceArtifact],
) -> Result<(), String> {
    for artifact in artifacts {
        retained_file::prepare_workspace_parent(root, artifact.path)?;
    }
    Ok(())
}
