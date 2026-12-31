//! The folder that the games of one run start from.

use std::{
    fs::{self, File, OpenOptions},
    io,
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
};

use acacia_asset::RuntimeRole;
use acacia_build::TargetPlatform;
use acacia_file_lock::FileLock;

use crate::error::RunError;

/// The folder below the builds of a project that holds the folder of each run.
const RUNS: &str = "runs";

/// What the lock file of a run adds to the name of its folder.
const LOCK: &str = ".lock";

/// The folder of one run of the games or tests of a project,
/// `builds/runs/<name>`. Each game or test image that the run builds is
/// bundled there, through `BuildOptions::bundle_dir`, in place of the `bundle`
/// folder of its product, so no other build replaces what the run starts
/// from. A build still stages its product, and keeps the caches that make the
/// next one incremental, where every run finds them.
///
/// From the first bundle it is asked for, the run holds a lock on
/// `builds/runs/<name>.lock`, which no other process takes while the run
/// lasts, whatever its process id means there. The folder and its lock file go
/// when this drops, so it lives as long as anything starts from it. The folder
/// of a run that ended first, such as one that was killed, goes with the next
/// run of the project that finds its lock free.
#[derive(Debug)]
pub struct RunFolder {
    runs: PathBuf,
    held: OnceLock<Held>,
}

impl RunFolder {
    /// The folder of a run of the project at `project_dir`, which nothing has
    /// taken yet.
    pub fn new(project_dir: &Path) -> Self {
        Self {
            runs: acacia_paths::project_builds_dir(project_dir).join(RUNS),
            held: OnceLock::new(),
        }
    }

    /// Where the bundle of what the run builds of `role` for `target` goes,
    /// `<role>-<package token of target>`. The first call takes the folder for
    /// the run.
    pub fn bundle_dir(&self, role: RuntimeRole, target: TargetPlatform) -> Result<PathBuf, RunError> {
        let held = match self.held.get() {
            Some(held) => held,
            None => {
                let held = Held::take(&self.runs)?;
                self.held.get_or_init(|| held)
            }
        };
        let name = format!("{}-{}", role.as_str(), target.package_token());
        Ok(held.folder.join(name))
    }
}

/// The folder of a run with the lock that keeps it.
#[derive(Debug)]
struct Held {
    folder: PathBuf,
    lock_file: PathBuf,
    _lock: FileLock,
}

impl Held {
    /// Take a folder in `runs` that no other run has, once the folder of each
    /// run whose lock is free is gone. Runs take their folders one at a time,
    /// under the lock of `builds/runs.lock`, so none removes a folder that
    /// another one has just taken under the same name.
    fn take(runs: &Path) -> io::Result<Self> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        fs::create_dir_all(runs)?;
        let _taking = FileLock::lock(open_lock(&runs.with_extension("lock"), true)?)?;
        remove_unheld(runs);
        loop {
            let name = format!("{}-{}", std::process::id(), NEXT.fetch_add(1, Ordering::Relaxed));
            let lock_file = runs.join(format!("{name}{LOCK}"));
            let file = match create_lock(&lock_file) {
                Ok(file) => file,
                // A run of a process with the same id, in this process
                // namespace or another one, has this name.
                Err(error) if error.kind() == io::ErrorKind::AlreadyExists => continue,
                Err(error) => return Err(error),
            };
            return Ok(Self {
                folder: runs.join(name),
                lock_file,
                _lock: FileLock::lock(file)?,
            });
        }
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        remove(&self.folder, &self.lock_file);
    }
}

/// Remove the folder of each run in `runs` whose lock file no holder locks,
/// with the lock file. A folder whose lock file cannot be opened, or that
/// cannot be removed, is left for a later run.
fn remove_unheld(runs: &Path) {
    let Ok(entries) = fs::read_dir(runs) else {
        return;
    };
    for entry in entries.flatten() {
        let name = entry.file_name();
        let Some(run) = name.to_str().and_then(|name| name.strip_suffix(LOCK)) else {
            continue;
        };
        if run.is_empty() || run.starts_with('.') {
            continue;
        }
        let Ok(file) = open_lock(&entry.path(), false) else {
            continue;
        };
        if let Ok(_lock) = FileLock::try_lock(file) {
            remove(&runs.join(run), &entry.path());
        }
    }
}

/// Remove `folder`, and then `lock_file` unless the folder is still there.
fn remove(folder: &Path, lock_file: &Path) {
    match fs::remove_dir_all(folder) {
        Ok(()) => {}
        Err(error) if error.kind() == io::ErrorKind::NotFound => {}
        Err(_) => return,
    }
    let _ = fs::remove_file(lock_file);
}

/// Open the lock file at `path`, made first if `create` is set.
fn open_lock(path: &Path, create: bool) -> io::Result<File> {
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(create)
        .truncate(false)
        .open(path)
}

/// Make the lock file at `path`, which must not exist yet.
fn create_lock(path: &Path) -> io::Result<File> {
    OpenOptions::new().read(true).write(true).create_new(true).open(path)
}
