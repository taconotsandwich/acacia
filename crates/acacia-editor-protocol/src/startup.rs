//! What the editor reports to its launcher while it starts. The launcher
//! names a directory in [`STARTUP_DIR_ENV`]; the editor keeps a snapshot of
//! its start there and holds a lock in it for as long as it runs.

pub mod report;
pub mod snapshot;

use std::fs::{self, OpenOptions};
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};
use std::{error, fmt, io};

use acacia_file_lock::{FileLock, TryLockError};
use serde::{Deserialize, Serialize};

use snapshot::StartupSnapshot;

/// The variable the launcher names the startup directory in. Without it, as
/// in command-line and test runs, the editor reports nothing and takes no
/// lock.
pub const STARTUP_DIR_ENV: &str = "ACACIA_EDITOR_STARTUP_DIR";

/// The steps of an editor start, in the order they run.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum StartupStep {
    Boot,
    Packages,
    Project,
    Import,
    World,
    Renderers,
    Extensions,
    Layout,
    Window,
}

impl StartupStep {
    pub const ALL: [Self; 9] = [
        Self::Boot,
        Self::Packages,
        Self::Project,
        Self::Import,
        Self::World,
        Self::Renderers,
        Self::Extensions,
        Self::Layout,
        Self::Window,
    ];
}

/// One thing the editor reports while it starts.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum StartupEvent {
    /// The editor began `step`. `detail` says what it is working on, or is
    /// empty. A step reported again is still running and takes the new
    /// detail.
    Step { step: StartupStep, detail: String },
    /// The current step finished `done` of its `total` items, when it knows
    /// the total; `label` names the item.
    Item {
        done: u64,
        total: Option<u64>,
        label: String,
    },
    /// The project is open and the window shows it.
    Ready,
    /// The project did not open, for `reason`.
    Failed { reason: String },
}

/// Where the editor's startup path reports its events. Code that opens a
/// project with nobody watching passes `&|_| {}`.
pub type StartupProgress<'a> = &'a dyn Fn(StartupEvent);

/// Milliseconds since the Unix epoch, the clock both sides of a start use.
pub fn unix_now_ms() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| u64::try_from(since.as_millis()).unwrap_or(u64::MAX))
}

/// The files of one project's startup directory. The editor writes them and
/// the launcher reads them; both name them through this.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct StartupFiles {
    dir: PathBuf,
}

impl StartupFiles {
    pub fn in_dir(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// The snapshot of the latest start.
    pub fn current(&self) -> PathBuf {
        self.dir.join("current.json")
    }

    /// The snapshot of the last start that reached Ready.
    pub fn last(&self) -> PathBuf {
        self.dir.join("last.json")
    }

    /// The lock an editor holds for its whole life.
    pub fn lock(&self) -> PathBuf {
        self.dir.join("editor.lock")
    }

    /// Whether an editor holds the lock. The probe holds a shared lock for an
    /// instant, so probes never wait on each other and an editor taking the
    /// lock waits on one for no longer than that.
    pub fn editor_running(&self) -> io::Result<bool> {
        let file = match OpenOptions::new().read(true).open(self.lock()) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(false),
            Err(error) => return Err(error),
        };
        match FileLock::try_lock_shared(file) {
            Ok(_) => Ok(false),
            Err(TryLockError::WouldBlock(_)) => Ok(true),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    /// The snapshot of the latest start, or `None` before the editor wrote
    /// one.
    pub fn read_current(&self) -> Result<Option<StartupSnapshot>, SnapshotError> {
        read_snapshot(&self.current())
    }

    /// The snapshot of the last start that reached Ready, if there was one.
    pub fn read_last(&self) -> Result<Option<StartupSnapshot>, SnapshotError> {
        read_snapshot(&self.last())
    }
}

fn read_snapshot(path: &Path) -> Result<Option<StartupSnapshot>, SnapshotError> {
    match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map(Some).map_err(SnapshotError::Parse),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(SnapshotError::Io(error)),
    }
}

/// Why a snapshot could not be read.
#[derive(Debug)]
pub enum SnapshotError {
    /// The file is there but could not be read.
    Io(io::Error),
    /// The file holds something other than a snapshot.
    Parse(serde_json::Error),
}

impl fmt::Display for SnapshotError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Io(error) => error.fmt(formatter),
            Self::Parse(error) => write!(formatter, "not a startup snapshot: {error}"),
        }
    }
}

impl error::Error for SnapshotError {}

#[cfg(test)]
#[path = "tests/startup/mod.rs"]
mod tests;
