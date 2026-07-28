use std::{
    collections::BTreeSet,
    fs::{File, OpenOptions},
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

const LOCK_FILE_NAME: &str = "acacia-dev-verify-run.lock";

pub(super) struct VerifyRunLock {
    file: Option<File>,
    reservation: LocalReservation,
}

impl VerifyRunLock {
    pub(super) fn acquire(root: &Path) -> Result<Self, String> {
        let path = lock_path(root)?;
        let reservation = LocalReservation::acquire(path.clone())?;
        let file = acquire_os_lock(&path)?;
        Ok(Self {
            file: Some(file),
            reservation,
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
            release_os_lock(file, self.reservation.path());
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

    fn path(&self) -> &Path {
        &self.path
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

#[cfg(unix)]
fn acquire_os_lock(path: &Path) -> Result<File, String> {
    use std::os::fd::AsRawFd;

    let file = OpenOptions::new()
        .create(true)
        .truncate(false)
        .read(true)
        .write(true)
        .open(path)
        .map_err(|error| format!("open verifier run lock {}: {error}", path.display()))?;
    // SAFETY: flock only observes the valid descriptor owned by `file`.
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result == 0 {
        return Ok(file);
    }
    let error = std::io::Error::last_os_error();
    if error.kind() == std::io::ErrorKind::WouldBlock {
        Err(lock_busy_message(path))
    } else {
        Err(format!(
            "acquire verifier run lock {}: {error}",
            path.display()
        ))
    }
}

#[cfg(not(unix))]
fn acquire_os_lock(path: &Path) -> Result<File, String> {
    // Without an advisory-lock dependency, the fallback is an exclusive
    // sentinel. It fails closed after a crash until the stale path is removed.
    OpenOptions::new()
        .create_new(true)
        .write(true)
        .open(path)
        .map_err(|error| {
            if error.kind() == std::io::ErrorKind::AlreadyExists {
                lock_busy_message(path)
            } else {
                format!("create verifier run lock {}: {error}", path.display())
            }
        })
}

#[cfg(unix)]
fn release_os_lock(file: File, _path: &Path) {
    use std::os::fd::AsRawFd;

    // SAFETY: flock only observes the valid descriptor owned by `file`.
    unsafe {
        libc::flock(file.as_raw_fd(), libc::LOCK_UN);
    }
}

#[cfg(not(unix))]
fn release_os_lock(file: File, path: &Path) {
    drop(file);
    let _ = std::fs::remove_file(path);
}

fn lock_busy_message(path: &Path) -> String {
    format!(
        "another verifier check is already using this workspace (lock: {})",
        path.display()
    )
}

#[cfg(test)]
mod tests {
    use super::{lock_path, VerifyRunLock, LOCK_FILE_NAME};
    use std::{
        path::{Path, PathBuf},
        process::{Command, Stdio},
    };

    const HELPER_MODE_ENV: &str = "ACACIA_TEST_VERIFY_RUN_LOCK_MODE";
    const HELPER_ROOT_ENV: &str = "ACACIA_TEST_VERIFY_RUN_LOCK_ROOT";

    #[test]
    fn same_process_acquisition_fails_closed_and_drop_releases_the_lock() {
        let root = git_workspace();
        let first = VerifyRunLock::acquire(root.path()).unwrap();
        let error = VerifyRunLock::acquire(root.path())
            .err()
            .expect("a concurrent verifier must not acquire the workspace lock");
        assert!(error.contains("already using this workspace"), "{error}");

        drop(first);
        VerifyRunLock::acquire(root.path()).unwrap();
    }

    #[test]
    fn cross_process_contention_reaches_the_os_lock_and_drop_releases_it() {
        if run_child_mode() {
            return;
        }

        let root = git_workspace();
        let first = VerifyRunLock::acquire(root.path()).unwrap();
        run_helper(
            root.path(),
            "contended",
            "verify::run_lock::tests::cross_process_contention_reaches_the_os_lock_and_drop_releases_it",
        );
        drop(first);
        run_helper(
            root.path(),
            "released",
            "verify::run_lock::tests::cross_process_contention_reaches_the_os_lock_and_drop_releases_it",
        );
    }

    #[test]
    fn deleting_target_cannot_bypass_cross_process_exclusion() {
        if run_child_mode() {
            return;
        }

        let root = git_workspace();
        std::fs::create_dir_all(root.path().join("target/acacia-dev")).unwrap();
        let first = VerifyRunLock::acquire(root.path()).unwrap();
        std::fs::remove_dir_all(root.path().join("target")).unwrap();
        run_helper(
            root.path(),
            "contended",
            "verify::run_lock::tests::deleting_target_cannot_bypass_cross_process_exclusion",
        );
        drop(first);
        run_helper(
            root.path(),
            "released",
            "verify::run_lock::tests::deleting_target_cannot_bypass_cross_process_exclusion",
        );
    }

    #[test]
    fn linked_worktree_file_resolves_its_actual_git_admin_directory() {
        let temp = tempfile::tempdir().unwrap();
        let root = temp.path().join("linked");
        let admin = temp.path().join("repo/.git/worktrees/linked");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&admin).unwrap();
        std::fs::write(root.join(".git"), "gitdir: ../repo/.git/worktrees/linked\n").unwrap();

        assert_eq!(
            lock_path(&root).unwrap(),
            std::fs::canonicalize(admin).unwrap().join(LOCK_FILE_NAME)
        );
    }

    fn git_workspace() -> tempfile::TempDir {
        let root = tempfile::tempdir().unwrap();
        std::fs::create_dir(root.path().join(".git")).unwrap();
        root
    }

    fn run_child_mode() -> bool {
        let Ok(mode) = std::env::var(HELPER_MODE_ENV) else {
            return false;
        };
        let root = std::env::var_os(HELPER_ROOT_ENV)
            .map(PathBuf::from)
            .expect("run-lock helper root");
        match mode.as_str() {
            "contended" => {
                let error = VerifyRunLock::acquire(&root)
                    .err()
                    .expect("another process holds the verifier lock");
                assert!(error.contains("already using this workspace"), "{error}");
            }
            "released" => {
                VerifyRunLock::acquire(&root)
                    .expect("the OS lock must become available after owner drop");
            }
            _ => panic!("unknown run-lock helper mode {mode:?}"),
        }
        true
    }

    fn run_helper(root: &Path, mode: &str, test_name: &str) {
        let status = Command::new(std::env::current_exe().expect("current test executable"))
            .args(["--exact", test_name, "--nocapture"])
            .env(HELPER_MODE_ENV, mode)
            .env(HELPER_ROOT_ENV, root)
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .expect("start run-lock helper process");
        assert!(status.success(), "run-lock helper mode {mode:?} failed");
    }
}
