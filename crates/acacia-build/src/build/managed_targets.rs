use std::{
    fs::{File, OpenOptions, TryLockError},
    io::{Read, Seek, SeekFrom, Write},
    path::PathBuf,
};

use acacia_asset::{hash_bytes, hash_file, Sha256Digest};

use super::{existing_targets_error, CliError};

/// A durable content receipt and OS lease distinguish interrupted Acacia builds
/// from user files and other live builds. Dropping releases the lease; explicit
/// cleanup removes the targets only while they still match our receipt.
pub(crate) struct InjectedTargets {
    pub(crate) path: Option<PathBuf>,
    digest: Option<Sha256Digest>,
    _lease: Option<File>,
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
        let state = parent.join(".acacia");
        std::fs::create_dir_all(&state)?;
        let mut lease = OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(state.join("managed-targets.lock"))?;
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
