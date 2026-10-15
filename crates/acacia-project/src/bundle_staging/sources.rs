use std::{
    io::{Error, ErrorKind},
    path::{Path, PathBuf},
};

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
            format!(
                "cannot resolve bundle source '{}': {error}",
                source.display()
            ),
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

pub(super) fn resource_tree(
    project_dir: &Path,
    source: &Path,
) -> Result<Vec<ResourceEntry>, Error> {
    let root = std::fs::canonicalize(project_dir)?;
    let mut entries = Vec::new();
    visit(&root, source, Path::new(""), &mut Vec::new(), &mut entries)?;
    Ok(entries)
}

fn visit(
    root: &Path,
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
        for entry in std::fs::read_dir(&resolved)? {
            let entry = entry?;
            visit(
                root,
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
