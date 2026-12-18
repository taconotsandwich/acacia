use std::{
    ffi::OsStr,
    fs::{File, OpenOptions},
    io,
    path::{Path, PathBuf},
    time::SystemTime,
};

use acacia_file_lock::{FileLock, TryLockError};

/// Image directories kept besides the one just published.
const RETAINED_OTHERS: usize = 1;

/// Keeps one published image from being pruned, and from being deleted on
/// Windows while a loaded executable holds it, until it drops.
#[derive(Debug)]
pub struct ImageLease {
    _lock: FileLock,
}

impl ImageLease {
    /// Hold `directory`, an image directory below an `images/` root, shared
    /// with every other holder. The lock file sits beside the directory so
    /// pruning can remove the directory while it holds the lock.
    pub fn acquire(directory: &Path) -> io::Result<Self> {
        let lock = FileLock::lock_shared(open_lock(directory)?)?;
        if !directory.is_dir() {
            return Err(io::Error::new(
                io::ErrorKind::NotFound,
                format!("image {} was removed", directory.display()),
            ));
        }
        Ok(Self { _lock: lock })
    }
}

fn lock_path(directory: &Path) -> io::Result<PathBuf> {
    let name = directory
        .file_name()
        .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "image directory has no name"))?;
    let mut lock = name.to_os_string();
    lock.push(".lock");
    Ok(directory.with_file_name(lock))
}

fn open_lock(directory: &Path) -> io::Result<File> {
    OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(lock_path(directory)?)
}

/// Mark `directory` as the newest image, then remove the older ones nobody
/// holds, keeping the newest one besides it and `current`, the image the
/// project's receipt points to. Failures leave an image for the next
/// publication and never fail this one.
pub(super) fn publish(directory: &Path, current: Option<&Path>) {
    if let Err(error) = open_lock(directory).and_then(|lock| lock.set_modified(SystemTime::now())) {
        tracing::warn!("mark project image {} published: {error}", directory.display());
    }
    if let Some(images) = directory.parent() {
        prune(images, &[directory.file_name(), current.and_then(Path::file_name)]);
    }
}

fn prune(images: &Path, kept: &[Option<&OsStr>]) {
    let entries = match std::fs::read_dir(images) {
        Ok(entries) => entries,
        Err(error) => {
            tracing::warn!("list project images {}: {error}", images.display());
            return;
        }
    };
    let mut others = entries
        .filter_map(Result::ok)
        .filter(|entry| {
            !kept.contains(&Some(entry.file_name().as_os_str())) && entry.file_type().is_ok_and(|k| k.is_dir())
        })
        .map(|entry| (stamp(&entry.path()), entry.path()))
        .collect::<Vec<_>>();
    others.sort_by(|left, right| right.cmp(left));
    for (_, directory) in others.into_iter().skip(RETAINED_OTHERS) {
        if let Err(error) = remove_unheld(&directory) {
            tracing::warn!("prune project image {}: {error}", directory.display());
        }
    }
}

fn remove_unheld(directory: &Path) -> io::Result<()> {
    let held = match FileLock::try_lock(open_lock(directory)?) {
        Ok(held) => held,
        Err(TryLockError::WouldBlock(_)) => return Ok(()),
        Err(TryLockError::IO(error)) => return Err(error),
    };
    let removed = std::fs::remove_dir_all(directory);
    drop(held);
    removed?;
    std::fs::remove_file(lock_path(directory)?)
}

/// When an image was last published, from its lock file, or from the
/// directory for an image published before lock files existed.
fn stamp(directory: &Path) -> SystemTime {
    lock_path(directory)
        .and_then(std::fs::metadata)
        .or_else(|_| std::fs::metadata(directory))
        .and_then(|metadata| metadata.modified())
        .unwrap_or(SystemTime::UNIX_EPOCH)
}
