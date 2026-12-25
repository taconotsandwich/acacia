use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use crate::InstallError;

use super::metadata::BundleReceipt;

pub(crate) fn transaction_token() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{timestamp}", std::process::id())
}

pub(crate) fn sibling_transaction_path(path: &Path, kind: &str, token: &str) -> Result<PathBuf, InstallError> {
    let parent = path.parent().ok_or_else(|| InstallError::PathMissingComponent {
        label: "bundle path",
        missing: "parent",
        path: path.to_path_buf(),
    })?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| InstallError::PathMissingComponent {
            label: "bundle path",
            missing: "valid name",
            path: path.to_path_buf(),
        })?;
    let candidate = parent.join(format!(".{name}.{kind}-{token}"));
    if path_entry_exists(&candidate)? {
        return Err(InstallError::StaleTransactionPath {
            label: "bundle transaction path",
            path: candidate,
        });
    }
    Ok(candidate)
}

pub(super) fn write_owner(path: &Path, owner: &BundleReceipt) -> Result<(), InstallError> {
    let marker = owner.shape.owner_marker(path);
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent).map_err(|source| InstallError::IO {
            action: "create",
            path: parent.to_path_buf(),
            source,
        })?;
    }
    fs::write(&marker, format!("{}\n", owner.token)).map_err(|source| InstallError::IO {
        action: "write ownership marker",
        path: marker,
        source,
    })
}

pub(super) fn validate_owned_payload(payload: &Path, owner: &BundleReceipt) -> Result<(), InstallError> {
    let metadata = fs::symlink_metadata(payload).map_err(|source| InstallError::IO {
        action: "inspect recorded bundle",
        path: payload.to_path_buf(),
        source,
    })?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(InstallError::InvalidPathKind {
            reason: "recorded bundle payload is not an owned directory",
            path: payload.to_path_buf(),
        });
    }
    let marker = owner.shape.owner_marker(payload);
    let marker_metadata = fs::symlink_metadata(&marker).map_err(|source| InstallError::IO {
        action: "inspect ownership marker",
        path: marker.clone(),
        source,
    })?;
    if !marker_metadata.is_file() || marker_metadata.file_type().is_symlink() {
        return Err(InstallError::UnownedPayload {
            payload: payload.to_path_buf(),
            reason: "ownership marker is not a regular file",
        });
    }
    let token = fs::read_to_string(&marker).map_err(|source| InstallError::IO {
        action: "read ownership marker",
        path: marker,
        source,
    })?;
    if token.trim_end() != owner.token {
        return Err(InstallError::UnownedPayload {
            payload: payload.to_path_buf(),
            reason: "ownership receipt does not match",
        });
    }
    Ok(())
}

pub(super) fn remove_owned_directory(path: &Path, owner: &BundleReceipt) -> Result<(), InstallError> {
    validate_owned_payload(path, owner)?;
    fs::remove_dir_all(path).map_err(|source| InstallError::IO {
        action: "remove bundle",
        path: path.to_path_buf(),
        source,
    })
}

/// Removes the directory at `path` unless something is in it.
pub(crate) fn remove_dir_if_empty(path: &Path) -> Result<(), InstallError> {
    match fs::remove_dir(path) {
        Ok(()) => Ok(()),
        Err(err) if matches!(err.kind(), ErrorKind::NotFound | ErrorKind::DirectoryNotEmpty) => Ok(()),
        Err(source) => Err(InstallError::IO {
            action: "remove",
            path: path.to_path_buf(),
            source,
        }),
    }
}

pub(crate) fn path_entry_exists(path: &Path) -> Result<bool, InstallError> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(source) => Err(InstallError::IO {
            action: "inspect",
            path: path.to_path_buf(),
            source,
        }),
    }
}
