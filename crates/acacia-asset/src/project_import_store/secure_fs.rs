use std::fs::{File, OpenOptions};
use std::path::{Component, Path};

use crate::{AssetRegistryError, Sha256Digest, hash::hash_reader};

use super::layout::{require_confined_directory, require_file};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum FileAccess {
    Read,
    Flush,
}

pub(super) fn open_confined_regular_file(
    project_root: &Path,
    path: &Path,
    name: &str,
    access: FileAccess,
) -> Result<File, AssetRegistryError> {
    let parent = path.parent().ok_or_else(|| {
        AssetRegistryError::Import(format!("{name} {} has no parent directory", path.display()))
    })?;
    require_confined_directory(project_root, parent)?;
    require_file(path, name)?;
    let file = open_no_follow(path, access)?;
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
) -> Result<Sha256Digest, AssetRegistryError> {
    Ok(hash_reader(open_confined_regular_file(
        project_root,
        path,
        name,
        FileAccess::Read,
    )?)?)
}

fn open_no_follow(path: &Path, access: FileAccess) -> Result<File, std::io::Error> {
    let mut options = OpenOptions::new();
    // FlushFileBuffers requires write access, even when no bytes are changed.
    options
        .read(true)
        .write(cfg!(windows) && access == FileAccess::Flush);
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
            "staged output path {} is not canonical",
            path.display()
        )));
    }
    Ok(())
}

#[cfg(test)]
#[path = "../tests/project_import_store/secure_fs.rs"]
mod tests;
