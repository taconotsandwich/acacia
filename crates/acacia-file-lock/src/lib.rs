#![forbid(unsafe_code)]

use std::{error, fmt, fs, fs::File, io};

/// An advisory lock on a file that is released when the guard drops.
///
/// std locks files with `flock` on Unix, and a `flock` lock belongs to the
/// open file description rather than the descriptor. A child that another
/// thread forks inherits the descriptor until it execs, so closing this
/// process's `File` alone leaves the lock held for as long as that child
/// lives. Dropping the guard unlocks explicitly, which releases the lock for
/// every descriptor sharing the description.
#[derive(Debug)]
pub struct FileLock {
    file: File,
}

/// A failed non-blocking lock; a held lock hands the file back for a retry.
#[derive(Debug)]
pub enum TryLockError {
    WouldBlock(File),
    Io(io::Error),
}

impl FileLock {
    /// Block until `file` holds an exclusive lock.
    #[expect(clippy::disallowed_methods, reason = "only this guard locks files")]
    pub fn lock(file: File) -> io::Result<Self> {
        file.lock()?;
        Ok(Self { file })
    }

    /// Take an exclusive lock on `file` if no other holder has one.
    #[expect(clippy::disallowed_methods, reason = "only this guard locks files")]
    pub fn try_lock(file: File) -> Result<Self, TryLockError> {
        let locked = file.try_lock();
        Self::locked(file, locked)
    }

    /// Block until `file` holds a shared lock.
    #[expect(clippy::disallowed_methods, reason = "only this guard locks files")]
    pub fn lock_shared(file: File) -> io::Result<Self> {
        file.lock_shared()?;
        Ok(Self { file })
    }

    /// Take a shared lock on `file` if no holder has an exclusive one.
    #[expect(clippy::disallowed_methods, reason = "only this guard locks files")]
    pub fn try_lock_shared(file: File) -> Result<Self, TryLockError> {
        let locked = file.try_lock_shared();
        Self::locked(file, locked)
    }

    pub fn file(&self) -> &File {
        &self.file
    }

    fn locked(file: File, locked: Result<(), fs::TryLockError>) -> Result<Self, TryLockError> {
        match locked {
            Ok(()) => Ok(Self { file }),
            Err(fs::TryLockError::WouldBlock) => Err(TryLockError::WouldBlock(file)),
            Err(fs::TryLockError::Error(error)) => Err(TryLockError::Io(error)),
        }
    }
}

impl Drop for FileLock {
    fn drop(&mut self) {
        let _ = self.file.unlock();
    }
}

impl fmt::Display for TryLockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::WouldBlock(_) => formatter.write_str("try_lock failed because the operation would block"),
            Self::Io(error) => error.fmt(formatter),
        }
    }
}

impl error::Error for TryLockError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::WouldBlock(_) => None,
            Self::Io(error) => Some(error),
        }
    }
}

#[cfg(test)]
#[path = "tests/lib.rs"]
mod tests;
