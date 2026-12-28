use std::{
    io::{Error, ErrorKind},
    path::{Path, PathBuf},
};

use crate::ignore::{IgnoreError, ProjectIgnore};

pub(super) struct ResourceEntry {
    pub source: PathBuf,
    pub relative: PathBuf,
    pub directory: bool,
}

pub(super) fn contained_source(project_dir: &Path, source: &Path) -> Result<PathBuf, Error> {
    let root = std::fs::canonicalize(project_dir)?;
    resolve(&root, source)
}

fn resolve(root: &Path, source: &Path) -> Result<PathBuf, Error> {
    let resolved = std::fs::canonicalize(source).map_err(|error| {
        Error::new(
            error.kind(),
            format!("cannot resolve bundle source '{}': {error}", source.display()),
        )
    })?;
    if !resolved.starts_with(root) {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!(
                "bundle source '{}' resolves outside project root '{}'",
                source.display(),
                root.display()
            ),
        ));
    }
    Ok(resolved)
}

pub(super) fn resource_tree(project_dir: &Path, source: &Path) -> Result<Vec<ResourceEntry>, Error> {
    let root = std::fs::canonicalize(project_dir)?;
    let ignore = ProjectIgnore::load(&root).map_err(|error| match error {
        IgnoreError::ReadDir { source, .. } | IgnoreError::ReadFile { source, .. } => source,
        IgnoreError::ParseRule { .. } => Error::new(ErrorKind::InvalidData, error.to_string()),
    })?;
    let mut entries = Vec::new();
    visit(&root, &ignore, source, Path::new(""), &mut Vec::new(), &mut entries)?;
    Ok(entries)
}

fn visit(
    root: &Path,
    ignore: &ProjectIgnore,
    source: &Path,
    relative: &Path,
    ancestors: &mut Vec<PathBuf>,
    entries: &mut Vec<ResourceEntry>,
) -> Result<(), Error> {
    let resolved = resolve(root, source)?;
    let metadata = std::fs::metadata(&resolved)?;
    if !metadata.is_dir() && !metadata.is_file() {
        return Err(Error::new(
            ErrorKind::InvalidInput,
            format!("unsupported bundle source '{}'", source.display()),
        ));
    }
    if !relative.as_os_str().is_empty()
        && (ignore.is_ignore_file(&resolved) || ignore.is_ignored(&resolved, metadata.is_dir()))
    {
        return Ok(());
    }
    entries.push(ResourceEntry {
        source: resolved.clone(),
        relative: relative.into(),
        directory: metadata.is_dir(),
    });
    if metadata.is_dir() {
        if ancestors.contains(&resolved) {
            return Err(Error::new(
                ErrorKind::InvalidInput,
                format!(
                    "bundle source '{}' contains a directory symlink cycle",
                    source.display()
                ),
            ));
        }
        ancestors.push(resolved.clone());
        let mut children = std::fs::read_dir(&resolved)?.collect::<Result<Vec<_>, _>>()?;
        children.sort_by_key(|entry| entry.file_name());
        for entry in children {
            visit(
                root,
                ignore,
                &entry.path(),
                &relative.join(entry.file_name()),
                ancestors,
                entries,
            )?;
        }
        ancestors.pop();
    }
    Ok(())
}
