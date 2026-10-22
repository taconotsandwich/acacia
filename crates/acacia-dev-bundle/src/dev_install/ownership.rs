use std::{
    fs,
    io::ErrorKind,
    path::{Path, PathBuf},
    time::{SystemTime, UNIX_EPOCH},
};

use super::metadata::BundleReceipt;

pub(crate) fn transaction_token() -> String {
    let timestamp = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_nanos())
        .unwrap_or_default();
    format!("{}-{timestamp}", std::process::id())
}

pub(crate) fn sibling_transaction_path(
    path: &Path,
    kind: &str,
    token: &str,
) -> Result<PathBuf, String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("bundle path has no parent: {}", path.display()))?;
    let name = path
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or_else(|| format!("bundle path has no valid name: {}", path.display()))?;
    let candidate = parent.join(format!(".{name}.{kind}-{token}"));
    if path_entry_exists(&candidate)? {
        return Err(format!(
            "stale bundle transaction path exists: {}",
            candidate.display()
        ));
    }
    Ok(candidate)
}

pub(super) fn write_owner(path: &Path, owner: &BundleReceipt) -> Result<(), String> {
    let marker = owner.shape.owner_marker(path);
    if let Some(parent) = marker.parent() {
        fs::create_dir_all(parent).map_err(|err| format!("create {}: {err}", parent.display()))?;
    }
    fs::write(&marker, format!("{}\n", owner.token))
        .map_err(|err| format!("write ownership marker {}: {err}", marker.display()))
}

pub(super) fn validate_owned_payload(payload: &Path, owner: &BundleReceipt) -> Result<(), String> {
    let metadata = fs::symlink_metadata(payload)
        .map_err(|err| format!("inspect recorded bundle {}: {err}", payload.display()))?;
    if !metadata.is_dir() || metadata.file_type().is_symlink() {
        return Err(format!(
            "recorded bundle payload is not an owned directory: {}",
            payload.display()
        ));
    }
    let marker = owner.shape.owner_marker(payload);
    let marker_metadata = fs::symlink_metadata(&marker)
        .map_err(|err| format!("inspect ownership marker {}: {err}", marker.display()))?;
    if !marker_metadata.is_file() || marker_metadata.file_type().is_symlink() {
        return Err(format!(
            "refusing to alter unowned bundle payload {}; ownership marker is not a regular file",
            payload.display()
        ));
    }
    let token = fs::read_to_string(&marker)
        .map_err(|err| format!("read ownership marker {}: {err}", marker.display()))?;
    if token.trim_end() != owner.token {
        return Err(format!(
            "refusing to alter unowned bundle payload {}; ownership receipt does not match",
            payload.display()
        ));
    }
    Ok(())
}

pub(super) fn remove_owned_directory(path: &Path, owner: &BundleReceipt) -> Result<(), String> {
    validate_owned_payload(path, owner)?;
    fs::remove_dir_all(path).map_err(|err| format!("remove bundle {}: {err}", path.display()))
}

pub(crate) fn path_entry_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(err) if err.kind() == ErrorKind::NotFound => Ok(false),
        Err(err) => Err(format!("inspect {}: {err}", path.display())),
    }
}
