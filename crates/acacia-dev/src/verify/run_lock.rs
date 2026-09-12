use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use fs4::{FileExt, TryLockError};

const LOCK_FILE_NAME: &str = "acacia-dev-verify-run.lock";

pub(super) struct VerifyRunLock {
    file: Option<File>,
    _reservation: LocalReservation,
}

impl VerifyRunLock {
    pub(super) fn acquire(root: &Path) -> Result<Self, String> {
        let path = lock_path(root)?;
        let reservation = LocalReservation::acquire(path.clone())?;
        let file = acquire_os_lock(&path)?;
        Ok(Self {
            file: Some(file),
            _reservation: reservation,
        })
    }
}

fn lock_path(root: &Path) -> Result<PathBuf, String> {
    let dot_git = root.join(".git");
    let metadata = std::fs::metadata(&dot_git).map_err(|error| {
        format!(
            "inspect Git administrative path {}: {error}",
            dot_git.display()
        )
    })?;
    let admin = if metadata.is_dir() {
        dot_git
    } else if metadata.is_file() {
        let text = std::fs::read_to_string(&dot_git)
            .map_err(|error| format!("read linked-worktree file {}: {error}", dot_git.display()))?;
        let line = text.trim_end_matches(['\r', '\n']);
        if line.contains('\r') || line.contains('\n') {
            return Err(format!(
                "linked-worktree file must contain one gitdir line: {}",
                dot_git.display()
            ));
        }
        let value = line.strip_prefix("gitdir: ").ok_or_else(|| {
            format!(
                "linked-worktree file has no gitdir prefix: {}",
                dot_git.display()
            )
        })?;
        if value.is_empty() {
            return Err(format!(
                "linked-worktree file has an empty gitdir: {}",
                dot_git.display()
            ));
        }
        let path = PathBuf::from(value);
        if path.is_absolute() {
            path
        } else {
            root.join(path)
        }
    } else {
        return Err(format!(
            "Git administrative path is not a directory or file: {}",
            dot_git.display()
        ));
    };
    let admin = std::fs::canonicalize(&admin).map_err(|error| {
        format!(
            "resolve Git administrative directory {}: {error}",
            admin.display()
        )
    })?;
    if !admin.is_dir() {
        return Err(format!(
            "Git administrative path is not a directory: {}",
            admin.display()
        ));
    }
    Ok(admin.join(LOCK_FILE_NAME))
}

impl Drop for VerifyRunLock {
    fn drop(&mut self) {
        if let Some(file) = self.file.take() {
            let _ = FileExt::unlock(&file);
        }
    }
}

struct LocalReservation {
    path: PathBuf,
}

impl LocalReservation {
    fn acquire(path: PathBuf) -> Result<Self, String> {
        let mut held = held_locks()
            .lock()
            .map_err(|_| "verifier run lock bookkeeping is poisoned".to_string())?;
        if !held.insert(path.clone()) {
            return Err(lock_busy_message(&path));
        }
        Ok(Self { path })
    }
}

impl Drop for LocalReservation {
    fn drop(&mut self) {
        if let Ok(mut held) = held_locks().lock() {
            held.remove(&self.path);
        }
    }
}

fn held_locks() -> &'static Mutex<BTreeSet<PathBuf>> {
    static HELD_LOCKS: OnceLock<Mutex<BTreeSet<PathBuf>>> = OnceLock::new();
    HELD_LOCKS.get_or_init(|| Mutex::new(BTreeSet::new()))
}

fn acquire_os_lock(path: &Path) -> Result<File, String> {
    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("open verifier run lock {}: {error}", path.display()))?;
    match FileExt::try_lock(&file) {
        Ok(()) => Ok(file),
        Err(TryLockError::WouldBlock) => Err(lock_busy_message(path)),
        Err(TryLockError::Error(error)) => Err(format!(
            "acquire verifier run lock {}: {error}",
            path.display()
        )),
    }
}

fn lock_busy_message(path: &Path) -> String {
    format!(
        "another verifier check is already using this workspace (lock: {})",
        path.display()
    )
}

#[cfg(test)]
#[path = "../tests/verify/run_lock/mod.rs"]
mod tests;
