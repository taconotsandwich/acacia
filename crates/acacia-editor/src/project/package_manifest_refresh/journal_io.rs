use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use super::*;

pub(super) fn read_head(path: &Path) -> Result<Option<Sha256Digest>, String> {
    let bytes = read_file(path, "read package refresh HEAD")?;
    let value = std::str::from_utf8(&bytes).map_err(|error| {
        format!(
            "package refresh HEAD {} is not UTF-8: {error}",
            path.display()
        )
    })?;
    let value = value
        .strip_suffix('\n')
        .ok_or_else(|| format!("package refresh HEAD {} lacks a newline", path.display()))?;
    if value == "none" {
        Ok(None)
    } else {
        Sha256Digest::parse(value).map(Some).map_err(|error| {
            format!(
                "package refresh HEAD {} is invalid: {error}",
                path.display()
            )
        })
    }
}

pub(super) fn head_bytes(head: Option<&Sha256Digest>) -> String {
    match head {
        Some(head) => format!("{head}\n"),
        None => ABSENT_HEAD.to_string(),
    }
}

pub(super) fn display_head(head: Option<&Sha256Digest>) -> &str {
    head.map_or("none", Sha256Digest::as_str)
}

pub(super) fn require_file_bytes(
    path: &Path,
    expected: &[u8],
    message: &str,
) -> Result<(), String> {
    let current = read_file(path, "read project manifest for comparison")?;
    if current == expected {
        Ok(())
    } else {
        Err(format!("{message}: {}", path.display()))
    }
}

pub(super) fn require_manifest_owned(
    manifest_path: &Path,
    original_manifest: &[u8],
    candidate_manifest: &[u8],
) -> Result<(), String> {
    let current = read_file(manifest_path, "read package refresh manifest")?;
    if current == original_manifest || current == candidate_manifest {
        Ok(())
    } else {
        Err(format!(
            "project manifest {} was edited outside the pending package refresh",
            manifest_path.display()
        ))
    }
}

pub(super) fn restore_manifest_and_retire(
    project_root: &Path,
    original_manifest: &[u8],
    candidate_manifest: &[u8],
    journal_root: &Path,
) -> Result<(), String> {
    let manifest_path = project_root.join("acacia.toml");
    require_manifest_owned(&manifest_path, original_manifest, candidate_manifest)?;
    write_project_file_atomically(&manifest_path, original_manifest)
        .map_err(|error| format!("failed to restore project manifest: {error}"))?;
    retire_directory(journal_root)
}

pub(super) fn read_file(path: &Path, operation: &str) -> Result<Vec<u8>, String> {
    let mut file = open_regular_file(path, operation)?;
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|error| format!("{operation} {}: {error}", path.display()))?;
    validate_open_file_identity(path, &file, operation)?;
    Ok(bytes)
}

pub(super) fn write_new_synced(path: &Path, contents: &[u8]) -> Result<(), String> {
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    require_directory(parent)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
        .map_err(|error| format!("failed to create {}: {error}", path.display()))?;
    file.write_all(contents)
        .map_err(|error| format!("failed to write {}: {error}", path.display()))?;
    file.sync_all()
        .map_err(|error| format!("failed to sync {}: {error}", path.display()))
}

pub(super) fn require_directory(path: &Path) -> Result<(), String> {
    let metadata = std::fs::symlink_metadata(path)
        .map_err(|error| format!("failed to inspect {}: {error}", path.display()))?;
    if metadata.file_type().is_dir() {
        Ok(())
    } else {
        Err(format!(
            "package refresh journal {} is not a directory",
            path.display()
        ))
    }
}

pub(super) fn canonical_project_root(project_root: &Path) -> Result<PathBuf, String> {
    let canonical = std::fs::canonicalize(project_root).map_err(|error| {
        format!(
            "failed to resolve project root {}: {error}",
            project_root.display()
        )
    })?;
    require_directory(&canonical)?;
    Ok(canonical)
}

pub(super) fn package_cache_root(project_root: &Path) -> Result<PathBuf, String> {
    let cache_root = acacia_paths::project_cache_dir(project_root);
    match std::fs::symlink_metadata(&cache_root) {
        Ok(metadata) if metadata.file_type().is_dir() => {}
        Ok(_) => {
            return Err(format!(
                "package refresh cache {} is not a regular directory",
                cache_root.display()
            ));
        }
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => {
            return Err(format!(
                "failed to inspect package refresh cache {}: {error}",
                cache_root.display()
            ));
        }
    }
    Ok(cache_root)
}

pub(super) fn ensure_package_cache_root(project_root: &Path) -> Result<PathBuf, String> {
    let cache_root = package_cache_root(project_root)?;
    if entry_exists(&cache_root)? {
        return Ok(cache_root);
    }
    match std::fs::create_dir(&cache_root) {
        Ok(()) => {}
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {
            require_directory(&cache_root)?;
        }
        Err(error) => {
            return Err(format!(
                "failed to create package refresh cache {}: {error}",
                cache_root.display()
            ));
        }
    }
    sync_directory(project_root)?;
    Ok(cache_root)
}

pub(super) fn entry_exists(path: &Path) -> Result<bool, String> {
    match std::fs::symlink_metadata(path) {
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("failed to inspect {}: {error}", path.display())),
    }
}

pub(super) fn retire_directory(path: &Path) -> Result<(), String> {
    require_directory(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    require_directory(parent)?;
    let retired = parent.join(format!("{RETIRED_PREFIX}{}", acacia_core::AssetId::new()));
    acacia_asset::durable_fs::rename(path, &retired).map_err(|error| {
        format!(
            "failed to retire package refresh journal {}: {error}",
            path.display()
        )
    })?;
    if std::fs::remove_dir_all(&retired).is_ok() {
        let _ = sync_directory(parent);
    }
    Ok(())
}

pub(super) fn remove_incomplete_directory(path: &Path, operation: &str) -> Result<(), String> {
    require_directory(path)?;
    let parent = path
        .parent()
        .ok_or_else(|| format!("{} has no parent directory", path.display()))?;
    require_directory(parent)?;
    std::fs::remove_dir_all(path)
        .map_err(|error| format!("{operation} {}: {error}", path.display()))?;
    sync_directory(parent)
}

pub(super) fn cleanup_retired_directories(project_root: &Path) -> Result<(), String> {
    let cache_root = package_cache_root(project_root)?;
    if !entry_exists(&cache_root)? {
        return Ok(());
    }
    for entry in std::fs::read_dir(&cache_root)
        .map_err(|error| format!("failed to read {}: {error}", cache_root.display()))?
    {
        let entry = entry.map_err(|error| {
            format!(
                "failed to inspect package refresh retirement in {}: {error}",
                cache_root.display()
            )
        })?;
        let name = entry.file_name();
        let Some(name) = name.to_str() else {
            continue;
        };
        if !name.starts_with(RETIRED_PREFIX) {
            continue;
        }
        let path = entry.path();
        require_directory(&path)?;
        std::fs::remove_dir_all(&path).map_err(|error| {
            format!(
                "failed to remove retired package refresh journal {}: {error}",
                path.display()
            )
        })?;
    }
    sync_directory(&cache_root)
}

pub(super) fn sync_directory(path: &Path) -> Result<(), String> {
    acacia_asset::durable_fs::sync_directory(path)
        .map_err(|error| format!("failed to sync directory {}: {error}", path.display()))
}

pub(super) fn clear_pre_wal_failure(
    write_fence: &mut ProjectImportWriteFence,
    journal_root: &Path,
    staging_root: &Path,
    cause: String,
) -> String {
    match entry_exists(journal_root) {
        Ok(true) => {
            return retain_recovery_marker(
                write_fence,
                &cause,
                format!(
                    "package refresh journal may be visible at {}",
                    journal_root.display()
                ),
            );
        }
        Ok(false) => {}
        Err(error) => {
            return retain_recovery_marker(
                write_fence,
                &cause,
                format!("cannot prove package refresh journal is absent: {error}"),
            );
        }
    }
    match entry_exists(staging_root) {
        Ok(true) => {
            if let Err(error) = remove_incomplete_directory(
                staging_root,
                "remove unpublished package refresh journal",
            ) {
                return retain_recovery_marker(
                    write_fence,
                    &cause,
                    format!("failed to abandon unpublished package refresh: {error}"),
                );
            }
        }
        Ok(false) => {}
        Err(error) => {
            return retain_recovery_marker(
                write_fence,
                &cause,
                format!("cannot inspect unpublished package refresh staging: {error}"),
            );
        }
    }
    match write_fence.clear() {
        Ok(()) => cause,
        Err(error) => format!("{cause}; failed to clear project import write fence: {error}"),
    }
}

fn retain_recovery_marker(
    write_fence: &mut ProjectImportWriteFence,
    cause: &str,
    detail: String,
) -> String {
    match write_fence.mark_pending() {
        Ok(()) => format!("{cause}; {detail}; recovery is required"),
        Err(error) => format!(
            "{cause}; {detail}; recovery is required, but its durable marker failed: {error}"
        ),
    }
}

fn open_regular_file(path: &Path, operation: &str) -> Result<File, String> {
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
    let file = options
        .open(path)
        .map_err(|error| format!("{operation} {}: {error}", path.display()))?;
    validate_open_file_identity(path, &file, operation)?;
    Ok(file)
}

fn validate_open_file_identity(path: &Path, file: &File, operation: &str) -> Result<(), String> {
    let opened = file
        .metadata()
        .map_err(|error| format!("{operation} {}: {error}", path.display()))?;
    let named = std::fs::symlink_metadata(path)
        .map_err(|error| format!("{operation} {}: {error}", path.display()))?;
    if !opened.file_type().is_file() || !named.file_type().is_file() {
        return Err(format!(
            "{operation} {}: path is not a regular file",
            path.display()
        ));
    }
    if !same_file_identity(&opened, &named) {
        return Err(format!(
            "{operation} {}: path changed while it was open",
            path.display()
        ));
    }
    Ok(())
}

#[cfg(unix)]
fn same_file_identity(opened: &std::fs::Metadata, named: &std::fs::Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;

    opened.dev() == named.dev() && opened.ino() == named.ino()
}

#[cfg(windows)]
fn same_file_identity(opened: &std::fs::Metadata, named: &std::fs::Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;

    match (
        opened.volume_serial_number(),
        opened.file_index(),
        named.volume_serial_number(),
        named.file_index(),
    ) {
        (Some(opened_volume), Some(opened_index), Some(named_volume), Some(named_index)) => {
            opened_volume == named_volume && opened_index == named_index
        }
        _ => false,
    }
}

#[cfg(not(any(unix, windows)))]
fn same_file_identity(_opened: &std::fs::Metadata, _named: &std::fs::Metadata) -> bool {
    false
}
