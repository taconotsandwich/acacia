use std::{fs, path::Path};

use super::BundleError;

pub(super) fn remove_dir_if_exists(path: &Path) -> Result<(), BundleError> {
    if path.exists() {
        fs::remove_dir_all(path).map_err(|source| BundleError::IO {
            action: "remove",
            path: path.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}

pub(super) fn ensure_parent(path: &Path) -> Result<(), BundleError> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent).map_err(|source| BundleError::IO {
            action: "create",
            path: parent.to_path_buf(),
            source,
        })?;
    }
    Ok(())
}

pub(super) fn write_text_file(path: &Path, text: &str) -> Result<(), BundleError> {
    ensure_parent(path)?;
    fs::write(path, text).map_err(|source| BundleError::IO {
        action: "write",
        path: path.to_path_buf(),
        source,
    })
}

pub(super) fn copy_file_to_dir(source: &Path, dest_dir: &Path) -> Result<(), BundleError> {
    fs::create_dir_all(dest_dir).map_err(|source| BundleError::IO {
        action: "create",
        path: dest_dir.to_path_buf(),
        source,
    })?;
    let file_name = source.file_name().ok_or_else(|| BundleError::MissingFileName {
        path: source.to_path_buf(),
    })?;
    let dest = dest_dir.join(file_name);
    fs::copy(source, &dest).map_err(|err| BundleError::CopyPath {
        source_path: source.to_path_buf(),
        destination: dest,
        source: err,
    })?;
    Ok(())
}

pub(super) fn copy_dir_contents(source_dir: &Path, dest_dir: &Path) -> Result<(), BundleError> {
    acacia_fs::copy_dir_recursive(source_dir, dest_dir).map_err(|source| BundleError::CopyPath {
        source_path: source_dir.to_path_buf(),
        destination: dest_dir.to_path_buf(),
        source,
    })
}

#[cfg(unix)]
pub(super) fn symlink_file_replace(source: &Path, dest: &Path) -> Result<(), BundleError> {
    if dest.exists() || dest.is_symlink() {
        fs::remove_file(dest).map_err(|source| BundleError::IO {
            action: "remove",
            path: dest.to_path_buf(),
            source,
        })?;
    }
    std::os::unix::fs::symlink(source, dest).map_err(|err| BundleError::SymlinkPath {
        link: dest.to_path_buf(),
        target: source.to_path_buf(),
        source: err,
    })
}

#[cfg(not(unix))]
pub(super) fn symlink_file_replace(source: &Path, dest: &Path) -> Result<(), BundleError> {
    if dest.exists() {
        fs::remove_file(dest).map_err(|source| BundleError::IO {
            action: "remove",
            path: dest.to_path_buf(),
            source,
        })?;
    }
    fs::copy(source, dest).map(|_| ()).map_err(|err| BundleError::CopyPath {
        source_path: source.to_path_buf(),
        destination: dest.to_path_buf(),
        source: err,
    })
}
