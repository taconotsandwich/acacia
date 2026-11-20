use std::{
    fs::{File, OpenOptions},
    io::{Read, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
};

use acacia_asset::{Sha256Digest, hash_bytes, hash_file};
use acacia_file_lock::{FileLock, TryLockError};

use super::{CliError, existing_targets_error};

#[path = "managed_targets/identity.rs"]
mod identity;
use identity::Identity;

/// A durable content receipt and OS lease distinguish interrupted Acacia builds
/// from user files and other live builds. Dropping releases the lease; explicit
/// cleanup removes the targets only while they still match our receipt.
pub(crate) struct InjectedTargets {
    pub(crate) path: Option<PathBuf>,
    digest: Option<Sha256Digest>,
    _lease: Option<FileLock>,
}

impl InjectedTargets {
    pub(super) fn empty() -> Self {
        Self {
            path: None,
            digest: None,
            _lease: None,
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
        if !std::fs::symlink_metadata(&state)?.file_type().is_dir() {
            return Err(CliError::Other(format!(
                "script build state {} must be a directory, not a link",
                state.display()
            )));
        }
        let state_identity = Identity::at(&state)?;
        let lease_path = state.join("managed-targets.lock");
        let lease = match FileLock::try_lock(open_lease(&lease_path)?) {
            Ok(lease) => lease,
            Err(TryLockError::WouldBlock(_)) => {
                return Err(CliError::Other(format!(
                    "another Acacia script build owns {}",
                    path.display()
                )));
            }
            Err(TryLockError::Error(error)) => return Err(error.into()),
        };
        validate_lease(&state, &state_identity, &lease_path, lease.file())?;
        let mut receipt = String::new();
        lease.file().read_to_string(&mut receipt)?;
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
        validate_lease(&state, &state_identity, &lease_path, lease.file())?;
        lease.file().seek(SeekFrom::Start(0))?;
        lease.file().set_len(0)?;
        lease.file().write_all(digest.as_str().as_bytes())?;
        lease.file().sync_all()?;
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
            _lease: Some(lease),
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
    state_identity: &Identity,
    path: &Path,
    file: &File,
) -> Result<(), CliError> {
    let named_state = std::fs::symlink_metadata(state)?;
    if !named_state.file_type().is_dir() || !state_identity.same_file(&Identity::at(state)?) {
        return Err(CliError::Other(format!(
            "script build state {} changed while acquiring its lease",
            state.display()
        )));
    }
    let opened = file.metadata()?;
    let named = std::fs::symlink_metadata(path)?;
    let opened_identity = Identity::of(file)?;
    let named_identity = Identity::at(path)?;
    if !opened.file_type().is_file()
        || !named.file_type().is_file()
        || !opened_identity.same_file(&named_identity)
        || !opened_identity.has_single_link()
        || !named_identity.has_single_link()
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

#[cfg(test)]
#[path = "../tests/build/managed_targets.rs"]
mod tests;
