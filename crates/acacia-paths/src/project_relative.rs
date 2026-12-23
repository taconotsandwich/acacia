//! Paths a project's own files name inside that project, such as the world
//! its manifest starts with or an asset the editor writes. A project can
//! come from anywhere, so each such path must be relative, must not climb
//! out with `..`, and must still lie in the project once every link on the
//! way is followed.

use std::path::{Component, Path, PathBuf};

/// Why a path a project names is refused.
#[derive(Debug, thiserror::Error)]
pub enum ProjectRelativePathError {
    /// The path is empty, holds a control character, is absolute, names a
    /// drive or share, or climbs with `..`.
    #[error("'{0}' is not a relative path inside the project")]
    NotRelative(String),
    /// The path leads out of the project through a link.
    #[error("'{0}' resolves outside the project")]
    OutsideProject(String),
    /// The project folder or a folder on the path could not be resolved.
    #[error("resolve {}: {source}", path.display())]
    Resolve {
        path: PathBuf,
        #[source]
        source: std::io::Error,
    },
}

/// `path` with `/` separators and no `.` parts, when it is relative and
/// stays inside whatever folder it is joined to. Backslashes count as
/// separators on every platform, so a path written on Windows reads the
/// same elsewhere.
pub fn normalize_project_relative_path(path: &str) -> Result<String, ProjectRelativePathError> {
    let value = path.trim().replace('\\', "/");
    if value.is_empty() || value.chars().any(char::is_control) {
        return Err(ProjectRelativePathError::NotRelative(value));
    }

    let normalized =
        normalize_relative_components(&value).ok_or_else(|| ProjectRelativePathError::NotRelative(value.clone()))?;
    if normalized.split('/').next().is_some_and(|part| part.ends_with(':')) {
        return Err(ProjectRelativePathError::NotRelative(value));
    }
    Ok(normalized)
}

/// The normalized `relative_path` and its file in `project_dir`, which must
/// exist and resolve inside the project.
pub fn existing_project_relative_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), ProjectRelativePathError> {
    let normalized = normalize_project_relative_path(relative_path)?;
    let candidate = project_dir.join(&normalized);
    let project_root = canonicalize(project_dir)?;
    let target = canonicalize(&candidate)?;
    if !target.starts_with(&project_root) {
        return Err(ProjectRelativePathError::OutsideProject(normalized));
    }
    Ok((normalized, candidate))
}

/// The normalized `relative_path` and its file in `project_dir`, which may
/// not exist yet. The file, or else its nearest existing folder, must
/// resolve inside the project, so writing it cannot reach outside.
pub fn writable_project_relative_file(
    project_dir: &Path,
    relative_path: &str,
) -> Result<(String, PathBuf), ProjectRelativePathError> {
    let normalized = normalize_project_relative_path(relative_path)?;
    let candidate = project_dir.join(&normalized);
    let project_root = canonicalize(project_dir)?;
    let target = match candidate.canonicalize() {
        Ok(target) => target,
        Err(err) if err.kind() == std::io::ErrorKind::NotFound => canonical_existing_parent(&candidate, &normalized)?,
        Err(source) => {
            return Err(ProjectRelativePathError::Resolve {
                path: candidate,
                source,
            });
        }
    };
    if !target.starts_with(&project_root) {
        return Err(ProjectRelativePathError::OutsideProject(normalized));
    }
    Ok((normalized, candidate))
}

fn canonicalize(path: &Path) -> Result<PathBuf, ProjectRelativePathError> {
    path.canonicalize().map_err(|source| ProjectRelativePathError::Resolve {
        path: path.to_path_buf(),
        source,
    })
}

fn canonical_existing_parent(candidate: &Path, normalized: &str) -> Result<PathBuf, ProjectRelativePathError> {
    let mut parent = candidate
        .parent()
        .ok_or_else(|| ProjectRelativePathError::NotRelative(normalized.to_string()))?;
    loop {
        match parent.canonicalize() {
            Ok(path) => return Ok(path),
            Err(err) if err.kind() == std::io::ErrorKind::NotFound => {
                parent = parent
                    .parent()
                    .ok_or_else(|| ProjectRelativePathError::NotRelative(normalized.to_string()))?;
            }
            Err(source) => {
                return Err(ProjectRelativePathError::Resolve {
                    path: parent.to_path_buf(),
                    source,
                });
            }
        }
    }
}

fn normalize_relative_components(value: &str) -> Option<String> {
    let mut parts = Vec::new();
    for component in Path::new(value).components() {
        match component {
            Component::Normal(part) => parts.push(part.to_str()?.to_string()),
            Component::CurDir => {}
            Component::ParentDir | Component::RootDir | Component::Prefix(_) => return None,
        }
    }

    (!parts.is_empty()).then(|| parts.join("/"))
}

#[cfg(test)]
#[path = "tests/project_relative.rs"]
mod tests;
