use std::fs::{File, OpenOptions};
use std::path::{Component, Path, PathBuf};

use crate::{hash::hash_reader, AssetRegistryError};

use super::layout::{require_confined_directory, require_directory, require_file, sync_directory};

pub(super) fn open_confined_regular_file(
    project_root: &Path,
    path: &Path,
    name: &str,
) -> Result<File, AssetRegistryError> {
    let parent = path.parent().ok_or_else(|| {
        AssetRegistryError::Import(format!("{name} {} has no parent directory", path.display()))
    })?;
    require_confined_directory(project_root, parent)?;
    require_file(path, name)?;
    let file = open_no_follow(path)?;
    if !file.metadata()?.file_type().is_file() {
        return Err(AssetRegistryError::Import(format!(
            "{name} {} is not a regular file",
            path.display()
        )));
    }
    Ok(file)
}

pub(super) fn hash_confined_regular_file(
    project_root: &Path,
    path: &Path,
    name: &str,
) -> Result<String, AssetRegistryError> {
    Ok(hash_reader(open_confined_regular_file(
        project_root,
        path,
        name,
    )?)?)
}

fn open_no_follow(path: &Path) -> Result<File, std::io::Error> {
    let mut options = OpenOptions::new();
    options.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.custom_flags(libc::O_NOFOLLOW);
    }
    #[cfg(windows)]
    {
        use std::os::windows::fs::OpenOptionsExt;
        const FILE_FLAG_OPEN_REPARSE_POINT: u32 = 0x0020_0000;
        options.custom_flags(FILE_FLAG_OPEN_REPARSE_POINT);
    }
    options.open(path)
}

pub(super) fn validate_relative_components(path: &Path) -> Result<(), AssetRegistryError> {
    if path.as_os_str().is_empty()
        || path.to_str().is_none_or(|value| value.contains('\\'))
        || path
            .components()
            .any(|component| !matches!(component, Component::Normal(_)))
    {
        return Err(AssetRegistryError::Import(format!(
            "staged artifact path {} is not canonical",
            path.display()
        )));
    }
    Ok(())
}

pub(super) fn sorted_entries(path: &Path) -> Result<Vec<PathBuf>, AssetRegistryError> {
    let mut entries = std::fs::read_dir(path)?
        .map(|entry| entry.map(|entry| entry.path()))
        .collect::<Result<Vec<_>, _>>()?;
    entries.sort();
    Ok(entries)
}

pub(super) fn sync_tree(path: &Path) -> Result<(), AssetRegistryError> {
    require_directory(path, "artifact tree")?;
    for entry in sorted_entries(path)? {
        let metadata = std::fs::symlink_metadata(&entry)?;
        if metadata.file_type().is_dir() {
            sync_tree(&entry)?;
        } else if metadata.file_type().is_file() {
            File::open(&entry)?.sync_all()?;
        } else {
            return Err(AssetRegistryError::Import(format!(
                "artifact tree entry {} is not regular",
                entry.display()
            )));
        }
    }
    sync_directory(path)
}
