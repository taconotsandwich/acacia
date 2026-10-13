use std::{
    fs::{File, Metadata, OpenOptions, TryLockError},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use acacia_asset::{hash_bytes, hash_file, Sha256Digest};

use super::{existing_targets_error, CliError};

/// A durable content receipt and OS lease distinguish interrupted Acacia builds
/// from user files and other live builds. Dropping releases the lease; explicit
/// cleanup removes the targets only while they still match our receipt.
pub(crate) struct InjectedTargets {
    pub(crate) path: Option<PathBuf>,
    digest: Option<Sha256Digest>,
    lease: Option<File>,
}

impl InjectedTargets {
    pub(super) fn empty() -> Self {
        Self {
            path: None,
            digest: None,
            lease: None,
        }
    }

    pub(super) fn create(path: PathBuf, body: &[u8]) -> Result<Self, CliError> {
        let parent = path.parent().expect("targets path has a scripts directory");
        let state = parent.join(acacia_paths::PROJECT_MACHINE_LOCAL_DIR);
        match std::fs::create_dir(&state) {
            Ok(()) => {}
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(error) => return Err(error.into()),
        }
        let state_identity = std::fs::symlink_metadata(&state)?;
        if !state_identity.file_type().is_dir() {
            return Err(CliError::Other(format!(
                "script build state {} must be a directory, not a link",
                state.display()
            )));
        }
        let lease_path = state.join("managed-targets.lock");
        let mut lease = open_lease(&lease_path)?;
        match lease.try_lock() {
            Ok(()) => {}
            Err(TryLockError::WouldBlock) => {
                return Err(CliError::Other(format!(
                    "another Acacia script build owns {}",
                    path.display()
                )))
            }
            Err(TryLockError::Error(error)) => return Err(error.into()),
        }
        validate_lease(&state, &state_identity, &lease_path, &lease)?;
        let mut receipt = String::new();
        lease.read_to_string(&mut receipt)?;
        match std::fs::symlink_metadata(&path) {
            Ok(metadata) => {
                if !metadata.file_type().is_file() || hash_file(&path)?.as_str() != receipt {
                    return Err(existing_targets_error(&path));
                }
                std::fs::remove_file(&path)?;
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
            Err(error) => return Err(error.into()),
        }

        let digest = hash_bytes(body);
        let mut staged = tempfile::NamedTempFile::new_in(parent)?;
        staged.write_all(body)?;
        staged.as_file().sync_all()?;
        validate_lease(&state, &state_identity, &lease_path, &lease)?;
        lease.seek(SeekFrom::Start(0))?;
        lease.set_len(0)?;
        lease.write_all(digest.as_str().as_bytes())?;
        lease.sync_all()?;
        staged.persist_noclobber(&path).map_err(|error| {
            if error.error.kind() == std::io::ErrorKind::AlreadyExists {
                existing_targets_error(&path)
            } else {
                error.error.into()
            }
        })?;
        Ok(Self {
            path: Some(path),
            digest: Some(digest),
            lease: Some(lease),
        })
    }

    pub(crate) fn cleanup(self) -> std::io::Result<()> {
        if let (Some(path), Some(digest)) = (&self.path, &self.digest) {
            let metadata = std::fs::symlink_metadata(path)?;
            if !metadata.file_type().is_file() || hash_file(path)? != *digest {
                return Err(std::io::Error::other(format!(
                    "generated targets changed during the build; preserving {}",
                    path.display()
                )));
            }
            std::fs::remove_file(path)?;
        }
        Ok(())
    }
}

impl Drop for InjectedTargets {
    fn drop(&mut self) {
        // Closing the lease alone keeps it locked while a child that another
        // thread is spawning still shares the descriptor before its exec.
        if let Some(lease) = &self.lease {
            let _ = lease.unlock();
        }
    }
}

fn open_lease(path: &Path) -> Result<File, CliError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => {}
        Ok(_) => return Err(invalid_lease_error(path)),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {}
        Err(error) => return Err(error.into()),
    }
    let mut options = OpenOptions::new();
    options.create(true).truncate(false).read(true).write(true);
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
    Ok(options.open(path)?)
}

fn validate_lease(
    state: &Path,
    state_identity: &Metadata,
    path: &Path,
    file: &File,
) -> Result<(), CliError> {
    let named_state = std::fs::symlink_metadata(state)?;
    if !named_state.file_type().is_dir() || !same_identity(state_identity, &named_state) {
        return Err(CliError::Other(format!(
            "script build state {} changed while acquiring its lease",
            state.display()
        )));
    }
    let opened = file.metadata()?;
    let named = std::fs::symlink_metadata(path)?;
    if !opened.file_type().is_file()
        || !named.file_type().is_file()
        || !same_identity(&opened, &named)
        || !has_single_link(&opened)
        || !has_single_link(&named)
    {
        return Err(invalid_lease_error(path));
    }
    Ok(())
}

fn invalid_lease_error(path: &Path) -> CliError {
    CliError::Other(format!(
        "script build receipt {} must be one unchanged regular file without links",
        path.display()
    ))
}

#[cfg(unix)]
fn same_identity(first: &Metadata, second: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    first.dev() == second.dev() && first.ino() == second.ino()
}

#[cfg(unix)]
fn has_single_link(metadata: &Metadata) -> bool {
    use std::os::unix::fs::MetadataExt;
    metadata.nlink() == 1
}

#[cfg(windows)]
fn same_identity(first: &Metadata, second: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    match (
        first.volume_serial_number(),
        first.file_index(),
        second.volume_serial_number(),
        second.file_index(),
    ) {
        (Some(first_volume), Some(first_index), Some(second_volume), Some(second_index)) => {
            first_volume == second_volume && first_index == second_index
        }
        _ => false,
    }
}

#[cfg(windows)]
fn has_single_link(metadata: &Metadata) -> bool {
    use std::os::windows::fs::MetadataExt;
    metadata.number_of_links() == Some(1)
}

#[cfg(not(any(unix, windows)))]
fn same_identity(_first: &Metadata, _second: &Metadata) -> bool {
    false
}

#[cfg(not(any(unix, windows)))]
fn has_single_link(_metadata: &Metadata) -> bool {
    false
}

#[cfg(test)]
#[path = "../tests/build/managed_targets.rs"]
mod tests;
