use std::{
    io,
    path::{Component, Path, PathBuf},
};

#[derive(Debug, thiserror::Error)]
pub enum WorkspaceArtifactError {
    #[error("declared artifact was not produced: {0}")]
    NotProduced(#[source] Box<WorkspaceArtifactError>),
    #[error("{}: {source}", path.display())]
    Metadata {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("{} is not a file", path.display())]
    NotAFile { path: PathBuf },
    #[error("{} is empty", path.display())]
    EmptyFile { path: PathBuf },
    #[error("{} is not executable", path.display())]
    NotExecutable { path: PathBuf },
    #[error("workspace artifact path must stay beneath the workspace: {path}")]
    OutsideWorkspace { path: String },
    #[error("workspace artifact path must be nonempty, canonical, and workspace-relative: {path:?}")]
    InvalidRelativePath { path: String },
    #[error("workspace path contains a symbolic link: {}", path.display())]
    SymlinkComponent { path: PathBuf },
    #[error("inspect workspace path component {}: {source}", path.display())]
    InspectComponent {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("canonicalize workspace {}: {source}", path.display())]
    CanonicalizeWorkspace {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("workspace artifact has no existing ancestor: {}", path.display())]
    NoExistingAncestor { path: PathBuf },
    #[error("canonicalize artifact ancestor {}: {source}", path.display())]
    CanonicalizeAncestor {
        path: PathBuf,
        #[source]
        source: io::Error,
    },
    #[error("workspace artifact escapes through a symlink: {}", path.display())]
    EscapesViaSymlink { path: PathBuf },
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArtifactKind {
    File,
    Executable,
}

/// A producing step passes only if each output it declares is a nonempty
/// regular file beneath `root`, executable when declared as an executable.
pub fn require_produced(root: &Path, relative_path: &str, kind: ArtifactKind) -> Result<(), WorkspaceArtifactError> {
    validate_produced(root, relative_path, kind).map_err(|source| WorkspaceArtifactError::NotProduced(Box::new(source)))
}

fn validate_produced(root: &Path, relative_path: &str, kind: ArtifactKind) -> Result<(), WorkspaceArtifactError> {
    let path = resolve_workspace_path(root, relative_path)?;
    let metadata = path.metadata().map_err(|source| WorkspaceArtifactError::Metadata {
        path: path.clone(),
        source,
    })?;
    if !metadata.is_file() {
        return Err(WorkspaceArtifactError::NotAFile { path });
    }
    if metadata.len() == 0 {
        return Err(WorkspaceArtifactError::EmptyFile { path });
    }
    if kind == ArtifactKind::Executable {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            if metadata.permissions().mode() & 0o111 == 0 {
                return Err(WorkspaceArtifactError::NotExecutable { path });
            }
        }
    }
    Ok(())
}

pub fn resolve_workspace_path(root: &Path, relative_path: &str) -> Result<PathBuf, WorkspaceArtifactError> {
    validate_workspace_relative_path(relative_path)?;
    let relative = Path::new(relative_path);
    let resolved = root.join(relative);
    ensure_existing_ancestor_within_root(root, &resolved)?;
    ensure_no_symlink_components(root, relative)?;
    Ok(resolved)
}

fn validate_workspace_relative_path(relative_path: &str) -> Result<(), WorkspaceArtifactError> {
    let relative = Path::new(relative_path);
    if relative.is_absolute()
        || relative.components().any(|component| {
            matches!(
                component,
                Component::ParentDir | Component::RootDir | Component::Prefix(_)
            )
        })
    {
        return Err(WorkspaceArtifactError::OutsideWorkspace {
            path: relative_path.to_owned(),
        });
    }
    if relative_path.is_empty()
        || relative_path.contains('\\')
        || relative_path.as_bytes().contains(&0)
        || relative
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
        || relative_path.split('/').any(|part| part.is_empty() || part == ".")
    {
        return Err(WorkspaceArtifactError::InvalidRelativePath {
            path: relative_path.to_owned(),
        });
    }
    Ok(())
}

fn ensure_no_symlink_components(root: &Path, relative: &Path) -> Result<(), WorkspaceArtifactError> {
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
                return Err(WorkspaceArtifactError::SymlinkComponent { path: current });
            }
            Ok(_) => {}
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => break,
            Err(source) => {
                return Err(WorkspaceArtifactError::InspectComponent { path: current, source });
            }
        }
    }
    Ok(())
}

fn ensure_existing_ancestor_within_root(root: &Path, path: &Path) -> Result<(), WorkspaceArtifactError> {
    let canonical_root = root
        .canonicalize()
        .map_err(|source| WorkspaceArtifactError::CanonicalizeWorkspace {
            path: root.to_path_buf(),
            source,
        })?;
    let mut ancestor = path;
    while !ancestor.exists() {
        ancestor = ancestor
            .parent()
            .ok_or_else(|| WorkspaceArtifactError::NoExistingAncestor {
                path: path.to_path_buf(),
            })?;
    }
    let canonical_ancestor =
        ancestor
            .canonicalize()
            .map_err(|source| WorkspaceArtifactError::CanonicalizeAncestor {
                path: ancestor.to_path_buf(),
                source,
            })?;
    if canonical_ancestor.starts_with(&canonical_root) {
        Ok(())
    } else {
        Err(WorkspaceArtifactError::EscapesViaSymlink {
            path: path.to_path_buf(),
        })
    }
}

#[cfg(test)]
#[path = "tests/workspace_artifacts/mod.rs"]
mod tests;
