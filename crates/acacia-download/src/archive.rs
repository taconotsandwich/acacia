use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Component, Path};

use flate2::read::GzDecoder;

use super::{DownloadControl, DownloadError};

const MAX_EXPANDED_BYTES: u64 = 4 * 1024 * 1024 * 1024;
const IO_CHUNK_BYTES: usize = 64 * 1024;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ArchiveFormat {
    TarGz,
    Zip,
}

/// Extracts regular files and directories into a fresh caller-owned directory.
pub fn extract(
    archive_path: &Path,
    format: ArchiveFormat,
    destination: &Path,
    control: &DownloadControl,
) -> Result<(), DownloadError> {
    control.check()?;
    match format {
        ArchiveFormat::TarGz => extract_tar_gz(archive_path, destination, control),
        ArchiveFormat::Zip => extract_zip(archive_path, destination, control),
    }
}

fn extract_tar_gz(archive_path: &Path, destination: &Path, control: &DownloadControl) -> Result<(), DownloadError> {
    let file = File::open(archive_path).map_err(|source| DownloadError::io("open archive", archive_path, source))?;
    let mut archive = tar::Archive::new(GzDecoder::new(file));
    let entries = archive
        .entries()
        .map_err(|error| DownloadError::Archive(error.to_string()))?;
    let mut expanded = 0_u64;
    for entry in entries {
        control.check()?;
        let mut entry = entry.map_err(|error| DownloadError::Archive(error.to_string()))?;
        let relative = entry
            .path()
            .map_err(|error| DownloadError::Archive(error.to_string()))?
            .into_owned();
        let entry_type = entry.header().entry_type();
        if !validate_relative_path(&relative)? {
            if entry_type.is_dir() {
                continue;
            }
            return Err(DownloadError::Archive(
                "archive root entry must be a directory".to_owned(),
            ));
        }
        let output = destination.join(&relative);
        if entry_type.is_dir() {
            create_directory(&output)?;
            continue;
        }
        if !entry_type.is_file() {
            return Err(DownloadError::Archive(format!(
                "unsupported tar entry type at {}",
                relative.display()
            )));
        }
        let mode = entry.header().mode().ok();
        expanded = write_file(&mut entry, &output, expanded, control)?;
        set_unix_mode(&output, mode)?;
    }
    Ok(())
}

fn extract_zip(archive_path: &Path, destination: &Path, control: &DownloadControl) -> Result<(), DownloadError> {
    let file = File::open(archive_path).map_err(|source| DownloadError::io("open archive", archive_path, source))?;
    let mut archive = zip::ZipArchive::new(file).map_err(|error| DownloadError::Archive(error.to_string()))?;
    let mut expanded = 0_u64;
    for index in 0..archive.len() {
        control.check()?;
        let mut entry = archive
            .by_index(index)
            .map_err(|error| DownloadError::Archive(error.to_string()))?;
        let relative = entry.enclosed_name().ok_or_else(|| {
            DownloadError::Archive(format!(
                "unsafe zip entry path {}",
                String::from_utf8_lossy(entry.name_raw())
            ))
        })?;
        if !validate_relative_path(&relative)? {
            if entry.is_dir() {
                continue;
            }
            return Err(DownloadError::Archive(
                "archive root entry must be a directory".to_owned(),
            ));
        }
        let output = destination.join(&relative);
        if entry.is_dir() {
            create_directory(&output)?;
            continue;
        }
        let mode = entry.unix_mode();
        let is_symlink = mode.is_some_and(|mode| mode & 0o170000 == 0o120000);
        if !entry.is_file() || is_symlink {
            return Err(DownloadError::Archive(format!(
                "unsupported zip entry type at {}",
                relative.display()
            )));
        }
        expanded = write_file(&mut entry, &output, expanded, control)?;
        set_unix_mode(&output, mode)?;
    }
    Ok(())
}

fn validate_relative_path(path: &Path) -> Result<bool, DownloadError> {
    if path.as_os_str().is_empty()
        || path
            .components()
            .any(|component| !matches!(component, Component::CurDir | Component::Normal(_)))
    {
        return Err(DownloadError::Archive(format!(
            "archive path is not a confined relative path: {}",
            path.display()
        )));
    }
    Ok(path
        .components()
        .any(|component| matches!(component, Component::Normal(_))))
}

fn create_directory(path: &Path) -> Result<(), DownloadError> {
    std::fs::create_dir_all(path).map_err(|source| DownloadError::io("create directory", path, source))
}

fn write_file(
    source: &mut impl Read,
    output: &Path,
    mut expanded: u64,
    control: &DownloadControl,
) -> Result<u64, DownloadError> {
    let parent = output
        .parent()
        .ok_or_else(|| DownloadError::Archive(format!("archive path has no parent: {}", output.display())))?;
    create_directory(parent)?;
    let mut destination = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(output)
        .map_err(|source| DownloadError::io("create file", output, source))?;
    let mut chunk = [0_u8; IO_CHUNK_BYTES];
    loop {
        control.check()?;
        let count = source.read(&mut chunk).map_err(|source| {
            DownloadError::Archive(format!("could not read archive entry {}: {source}", output.display()))
        })?;
        if count == 0 {
            break;
        }
        expanded = expanded
            .checked_add(count as u64)
            .filter(|total| *total <= MAX_EXPANDED_BYTES)
            .ok_or_else(|| DownloadError::Archive(format!("expanded exceeds {MAX_EXPANDED_BYTES} bytes")))?;
        destination
            .write_all(&chunk[..count])
            .map_err(|source| DownloadError::io("write file", output, source))?;
    }
    destination
        .flush()
        .map_err(|source| DownloadError::io("flush file", output, source))?;
    Ok(expanded)
}

#[cfg(unix)]
fn set_unix_mode(path: &Path, mode: Option<u32>) -> Result<(), DownloadError> {
    use std::os::unix::fs::PermissionsExt;

    if let Some(mode) = mode {
        std::fs::set_permissions(path, std::fs::Permissions::from_mode(mode & 0o777))
            .map_err(|source| DownloadError::io("set file permissions", path, source))?;
    }
    Ok(())
}

#[cfg(not(unix))]
fn set_unix_mode(_path: &Path, _mode: Option<u32>) -> Result<(), DownloadError> {
    Ok(())
}

#[cfg(test)]
#[path = "tests/archive.rs"]
mod tests;
