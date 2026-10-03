use std::{
    fs::Metadata,
    path::{Component, Path, PathBuf},
};

const USAGE: &str = "usage: acacia-dev produced-artifacts <path>...";

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ArtifactKind {
    File,
    Executable,
}

/// Checks the files a plain tool such as `dotnet build` was to write; the
/// acacia-dev producers check their own outputs.
pub(crate) fn produced_artifacts(args: Vec<String>) -> Result<(), String> {
    if args.is_empty() {
        return Err(USAGE.to_owned());
    }
    let root = crate::workspace_root()?;
    for path in &args {
        require_produced(&root, path, ArtifactKind::File)?;
    }
    Ok(())
}

/// A producing step passes only if each output it declares is a nonempty
/// regular file beneath `root`, executable when declared as an executable.
pub(crate) fn require_produced(
    root: &Path,
    relative_path: &str,
    kind: ArtifactKind,
) -> Result<(), String> {
    validate_artifact_content(root, relative_path, kind, true)
        .map(|_| ())
        .map_err(|reason| format!("declared artifact was not produced: {reason}"))
}

pub(crate) fn resolve_workspace_path(root: &Path, relative_path: &str) -> Result<PathBuf, String> {
    validate_workspace_relative_path(relative_path)?;
    let relative = Path::new(relative_path);
    let resolved = root.join(relative);
    ensure_existing_ancestor_within_root(root, &resolved)?;
    ensure_no_symlink_components(root, relative)?;
    Ok(resolved)
}

pub(crate) fn validate_workspace_relative_path(relative_path: &str) -> Result<(), String> {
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

pub(crate) fn validate_artifact_content(
    root: &Path,
    relative_path: &str,
    kind: ArtifactKind,
    output: bool,
) -> Result<PathBuf, String> {
    let path = resolve_workspace_path(root, relative_path)?;
    let metadata = path
        .metadata()
        .map_err(|error| format!("{}: {error}", path.display()))?;
    validate_artifact_metadata(&path, &metadata, kind, output)?;
    Ok(path)
}

pub(crate) fn validate_artifact_metadata(
    path: &Path,
    metadata: &Metadata,
    kind: ArtifactKind,
    output: bool,
) -> Result<(), String> {
    if !metadata.is_file() {
        return Err(format!("{} is not a file", path.display()));
    }
    if (output || kind == ArtifactKind::Executable) && metadata.len() == 0 {
        return Err(format!("{} is empty", path.display()));
    }
    if kind == ArtifactKind::Executable {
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

#[cfg(test)]
#[path = "tests/workspace_artifacts/mod.rs"]
mod tests;
