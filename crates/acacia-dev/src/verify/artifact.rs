use std::{
    collections::BTreeMap,
    fs::Metadata,
    path::{Component, Path, PathBuf},
};

use super::cache::file_digest;

mod retained_file;

pub(crate) use retained_file::RetainedFile;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ArtifactKind {
    File,
    Executable,
}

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

pub(crate) fn resolve_workspace_path(root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    validate_workspace_relative_path(relative_path)?;
    let relative = Path::new(relative_path);
    let resolved = root.join(relative);
    ensure_existing_ancestor_within_root(root, &resolved)?;
    ensure_no_symlink_components(root, relative)?;
    Ok(resolved)
}

fn validate_workspace_relative_path(relative_path: &str) -> Result<(), String> {
    let relative = Path::new(relative_path);
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(format!(
            "workspace artifact path must stay beneath the workspace: {relative_path}"
        ));
    }
    let normalized = relative
        .components()
        .fold(PathBuf::new(), |mut path, component| {
            if let Component::Normal(name) = component {
                path.push(name);
            }
            path
        });
    if relative_path.is_empty()
        || relative_path.contains('\\')
        || relative_path.as_bytes().contains(&0)
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || normalized.to_str() != Some(relative_path)
    {
        return Err(format!(
            "workspace artifact path must be nonempty, canonical, and workspace-relative: {relative_path:?}"
        ));
    }
    Ok(())
}

fn ensure_no_symlink_components(root: &Path, relative: &Path) -> Result<(), String> {
    let mut current = root.to_path_buf();
    for component in relative.components() {
        if component == Component::CurDir {
            continue;
        }
        let Component::Normal(name) = component else {
            continue;
        };
        current.push(name);
        match std::fs::symlink_metadata(&current) {
            Ok(metadata) if metadata.file_type().is_symlink() => {
                return Err(format!(
                    "workspace path contains a symbolic link: {}",
                    current.display()
                ))
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(error) => {
                return Err(format!(
                    "inspect workspace path component {}: {error}",
                    current.display()
                ))
            }
        }
    }
    Ok(())
}

fn ensure_existing_ancestor_within_root(root: &Path, path: &Path) -> Result<(), String> {
    let canonical_root = root
        .canonicalize()
        .map_err(|error| format!("canonicalize workspace {}: {error}", root.display()))?;
    let mut ancestor = path;
    while !ancestor.exists() {
        ancestor = ancestor.parent().ok_or_else(|| {
            format!(
                "workspace artifact has no existing ancestor: {}",
                path.display()
            )
        })?;
    }
    let canonical_ancestor = ancestor.canonicalize().map_err(|error| {
        format!(
            "canonicalize artifact ancestor {}: {error}",
            ancestor.display()
        )
    })?;
    if canonical_ancestor.starts_with(&canonical_root) {
        Ok(())
    } else {
        Err(format!(
            "workspace artifact escapes through a symlink: {}",
            path.display()
        ))
    }
}

pub(crate) fn validate_artifact(
    root: &Path,
    artifact: &WorkspaceArtifact,
) -> Result<PathBuf, String> {
    validate_artifact_content(root, artifact, false)
}

pub(crate) fn validate_output_artifact(
    root: &Path,
    artifact: &WorkspaceArtifact,
) -> Result<PathBuf, String> {
    validate_artifact_content(root, artifact, true)
}

pub(crate) fn validate_artifact_content(
    root: &Path,
    artifact: &WorkspaceArtifact,
    output: bool,
) -> Result<PathBuf, String> {
    let path = resolve_workspace_path(root, artifact.path)?;
    let metadata = path
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    validate_artifact_metadata(&path, &metadata, artifact, output)?;
    Ok(path)
}

pub(crate) fn read_output_artifact(
    root: &Path,
    artifact: &WorkspaceArtifact,
) -> Result<Vec<u8>, String> {
    let mut retained = RetainedFile::open_workspace(root, artifact.path)?;
    let metadata = retained.metadata("evidence artifact")?;
    validate_artifact_metadata(retained.path(), &metadata, artifact, true)?;
    retained.read_stable("evidence artifact")
}

fn validate_artifact_metadata(
    path: &Path,
    metadata: &Metadata,
    artifact: &WorkspaceArtifact,
    output: bool,
) -> Result<(), String> {
    if !metadata.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if (output || artifact.kind == ArtifactKind::Executable) && metadata.len() == 0 {
        return Err(format!("{} is empty", path.display()));
    }
    if artifact.kind == ArtifactKind::Executable {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(format!("{} is not executable", path.display()));
            }
        }
    }
    Ok(())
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
