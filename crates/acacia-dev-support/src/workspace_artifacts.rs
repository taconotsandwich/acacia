use std::{
    fmt, io,
    path::{Component, Path, PathBuf},
};

#[derive(Debug)]
pub enum WorkspaceArtifactError {
    NotProduced(Box<WorkspaceArtifactError>),
    Metadata { path: PathBuf, source: io::Error },
    NotAFile { path: PathBuf },
    EmptyFile { path: PathBuf },
    NotExecutable { path: PathBuf },
    OutsideWorkspace { path: String },
    InvalidRelativePath { path: String },
    SymlinkComponent { path: PathBuf },
    InspectComponent { path: PathBuf, source: io::Error },
    CanonicalizeWorkspace { path: PathBuf, source: io::Error },
    NoExistingAncestor { path: PathBuf },
    CanonicalizeAncestor { path: PathBuf, source: io::Error },
    EscapesViaSymlink { path: PathBuf },
}

impl fmt::Display for WorkspaceArtifactError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotProduced(source) => write!(f, "declared artifact was not produced: {source}"),
            Self::Metadata { path, source } => write!(f, "{}: {source}", path.display()),
            Self::NotAFile { path } => write!(f, "{} is not a file", path.display()),
            Self::EmptyFile { path } => write!(f, "{} is empty", path.display()),
            Self::NotExecutable { path } => write!(f, "{} is not executable", path.display()),
            Self::OutsideWorkspace { path } => {
                write!(f, "workspace artifact path must stay beneath the workspace: {path}")
            }
            Self::InvalidRelativePath { path } => write!(
                f,
                "workspace artifact path must be nonempty, canonical, and workspace-relative: {path:?}"
            ),
            Self::SymlinkComponent { path } => write!(f, "workspace path contains a symbolic link: {}", path.display()),
            Self::InspectComponent { path, source } => {
                write!(f, "inspect workspace path component {}: {source}", path.display())
            }
            Self::CanonicalizeWorkspace { path, source } => {
                write!(f, "canonicalize workspace {}: {source}", path.display())
            }
            Self::NoExistingAncestor { path } => {
                write!(f, "workspace artifact has no existing ancestor: {}", path.display())
            }
            Self::CanonicalizeAncestor { path, source } => {
                write!(f, "canonicalize artifact ancestor {}: {source}", path.display())
            }
            Self::EscapesViaSymlink { path } => {
                write!(f, "workspace artifact escapes through a symlink: {}", path.display())
            }
        }
    }
}

impl std::error::Error for WorkspaceArtifactError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::NotProduced(source) => Some(source.as_ref()),
            Self::Metadata { source, .. }
            | Self::InspectComponent { source, .. }
            | Self::CanonicalizeWorkspace { source, .. }
            | Self::CanonicalizeAncestor { source, .. } => Some(source),
            Self::NotAFile { .. }
            | Self::EmptyFile { .. }
            | Self::NotExecutable { .. }
            | Self::OutsideWorkspace { .. }
            | Self::InvalidRelativePath { .. }
            | Self::SymlinkComponent { .. }
            | Self::NoExistingAncestor { .. }
            | Self::EscapesViaSymlink { .. } => None,
        }
    }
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
