use std::{
    collections::BTreeSet,
    ffi::OsString,
    fs::{self, File},
    path::{Path, PathBuf},
};

use acacia_file_lock::FileLock;

/// Shared locks on the build folders a baseline's steps use, held until
/// dropped. run-steps removes a build folder once its steps end, but only
/// under an exclusive lock on the folder's lock file, `<folder>.lock`: while
/// this holds a shared one, the folder is left, and run-steps' detached
/// remover frees it when the locks go, which is when the process that holds
/// them ends, killed or not.
pub(super) struct FolderLocks {
    _locks: Vec<FileLock>,
}

impl FolderLocks {
    /// Locks each of `folders`, which need not exist yet. Taken before the
    /// baseline starts, so no remover can race its first step.
    pub(super) fn take(folders: &BTreeSet<PathBuf>) -> Result<Self, String> {
        let mut locks = Vec::new();
        for folder in folders {
            let lock = lock_file(folder);
            if let Some(parent) = lock.parent() {
                fs::create_dir_all(parent).map_err(|error| format!("create {}: {error}", parent.display()))?;
            }
            let file = File::options()
                .create(true)
                .append(true)
                .open(&lock)
                .map_err(|error| format!("open {}: {error}", lock.display()))?;
            locks.push(FileLock::lock_shared(file).map_err(|error| format!("lock {}: {error}", lock.display()))?);
        }
        Ok(Self { _locks: locks })
    }
}

/// The file run-steps locks to remove `folder`. It sits beside the folder
/// because a lock inside would go with the folder, and it is never removed,
/// so every holder and remover meets the same file.
fn lock_file(folder: &Path) -> PathBuf {
    let mut lock = OsString::from(folder);
    lock.push(".lock");
    PathBuf::from(lock)
}
