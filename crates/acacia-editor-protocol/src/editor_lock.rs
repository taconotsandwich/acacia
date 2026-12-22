//! The one editor a project may have open. An editor, windowed or headless,
//! holds the lock at [`lock_path`] for as long as it has the project open, and
//! describes itself in the record at [`record_path`]. The lock decides whether
//! an editor is open; the record only says which one. The OS releases the lock
//! when its process dies, so a record beside a free lock names no editor.

use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};
use std::{error, fmt, io, thread};

use acacia_file_lock::{FileLock, TryLockError};
use serde::{Deserialize, Serialize};

use crate::startup::report::write_atomically;

/// How long an editor that finds the lock held waits for the holder's record.
/// A holder is without one only for the instant between taking the lock and
/// writing the record, and between removing the record and releasing the lock.
const RECORD_WAIT: Duration = Duration::from_millis(500);

/// The time between two looks at a lock that was held.
const LOOK_INTERVAL: Duration = Duration::from_millis(1);

/// The folder the editor of `project` keeps its own files in.
pub fn editor_dir(project: &Path) -> PathBuf {
    project.join(".acacia").join("editor")
}

/// The lock the editor of `project` holds while it has the project open.
pub fn lock_path(project: &Path) -> PathBuf {
    editor_dir(project).join("editor.lock")
}

/// The [`EditorRecord`] of the editor that holds the lock of `project`.
pub fn record_path(project: &Path) -> PathBuf {
    editor_dir(project).join("editor.json")
}

/// How an editor hosts its session.
#[derive(Clone, Copy, Debug, Eq, PartialEq, Deserialize, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum HostMode {
    /// In a window.
    Live,
    Headless,
}

impl HostMode {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Live => "live",
            Self::Headless => "headless",
        }
    }
}

/// What an editor says about itself beside the lock it holds.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorRecord {
    pub pid: u32,
    pub mode: HostMode,
    /// Where the editor answers, or `None` while it does not.
    pub endpoint: Option<EditorEndpoint>,
}

/// The control endpoint of an editor.
#[derive(Clone, Debug, PartialEq, Eq, Deserialize, Serialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorEndpoint {
    pub session: String,
    /// The absolute path of the socket.
    pub socket: PathBuf,
}

/// The editor that holds a project's lock.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenEditor {
    /// `None` for the instants the holder has none, and when it cannot be
    /// read.
    pub record: Option<EditorRecord>,
}

impl fmt::Display for OpenEditor {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        let Some(record) = &self.record else {
            return formatter.write_str("an editor that is starting or closing");
        };
        let kind = match record.mode {
            HostMode::Live => "windowed",
            HostMode::Headless => "headless",
        };
        write!(formatter, "the {kind} editor with process id {}", record.pid)
    }
}

/// The editor that has `project` open, or `None` when nothing holds its lock,
/// whatever its record says. The look holds the lock shared for an instant, so
/// looks never wait on each other or on an editor.
pub fn find_editor(project: &Path) -> io::Result<Option<OpenEditor>> {
    let file = match File::open(lock_path(project)) {
        Ok(file) => file,
        Err(error) if matches!(error.kind(), io::ErrorKind::NotFound | io::ErrorKind::NotADirectory) => {
            return Ok(None);
        }
        Err(error) => return Err(error),
    };
    match FileLock::try_lock_shared(file) {
        Ok(_) => Ok(None),
        Err(TryLockError::WouldBlock(_)) => Ok(Some(OpenEditor {
            record: read_record(&record_path(project)),
        })),
        Err(TryLockError::IO(error)) => Err(error),
    }
}

fn read_record(path: &Path) -> Option<EditorRecord> {
    let record = match fs::read(path) {
        Ok(bytes) => serde_json::from_slice(&bytes).map_err(io::Error::from),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return None,
        Err(error) => Err(error),
    };
    record
        .inspect_err(|error| {
            tracing::warn!(%error, path = %path.display(), "could not read the record of an open editor");
        })
        .ok()
}

fn remove_record(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Err(error) if error.kind() != io::ErrorKind::NotFound => Err(error),
        _ => Ok(()),
    }
}

/// Fail, naming the editor, when one has `project` open. For a caller about to
/// start another process on the project, which is refused by the lock itself
/// but where nobody may see it.
pub fn ensure_closed(project: &Path) -> Result<(), EditorLockError> {
    match find_editor(project) {
        Ok(None) => Ok(()),
        Ok(Some(editor)) => Err(EditorLockError::AlreadyOpen {
            project: project.to_path_buf(),
            editor,
        }),
        Err(error) => Err(EditorLockError::IO {
            project: project.to_path_buf(),
            error,
        }),
    }
}

/// Why an editor could not have a project to itself.
#[derive(Debug)]
pub enum EditorLockError {
    /// Another editor holds it.
    AlreadyOpen { project: PathBuf, editor: OpenEditor },
    /// The lock or the record could not be read or written.
    IO { project: PathBuf, error: io::Error },
}

impl fmt::Display for EditorLockError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::AlreadyOpen { project, editor } => {
                write!(formatter, "project '{}' is already open in {editor}", project.display())
            }
            Self::IO { project, error } => {
                write!(
                    formatter,
                    "could not use the editor lock of project '{}': {error}",
                    project.display()
                )
            }
        }
    }
}

impl error::Error for EditorLockError {
    fn source(&self) -> Option<&(dyn error::Error + 'static)> {
        match self {
            Self::AlreadyOpen { .. } => None,
            Self::IO { error, .. } => Some(error),
        }
    }
}

/// The lock of one project, held by this editor. Dropping it removes the
/// record and then releases the lock.
#[derive(Debug)]
pub struct EditorLock {
    /// Canonical, so that every path to a project compares equal.
    project: PathBuf,
    mode: HostMode,
    _lock: FileLock,
}

impl EditorLock {
    /// Take the lock of the project folder `project` for this process, and
    /// write a record that has no endpoint yet. Fails at once, naming the
    /// holder, when another editor has the project open.
    pub fn acquire(project: &Path, mode: HostMode) -> Result<Self, EditorLockError> {
        let io_error = |error| EditorLockError::IO {
            project: project.to_path_buf(),
            error,
        };
        let project = project.canonicalize().map_err(io_error)?;
        let lock = take(&project)?;
        let lock = Self {
            project,
            mode,
            _lock: lock,
        };
        lock.write_record(None).map_err(io_error)?;
        Ok(lock)
    }

    fn write_record(&self, endpoint: Option<&EditorEndpoint>) -> io::Result<()> {
        let record = EditorRecord {
            pid: std::process::id(),
            mode: self.mode,
            endpoint: endpoint.cloned(),
        };
        write_atomically(&record_path(&self.project), &record)
    }
}

impl Drop for EditorLock {
    fn drop(&mut self) {
        let path = record_path(&self.project);
        if let Err(error) = remove_record(&path) {
            tracing::warn!(%error, path = %path.display(), "could not remove the record of this editor");
        }
    }
}

/// Take the lock exclusively. A shared holder is a caller looking, gone in an
/// instant; an exclusive one is another editor. The record an editor that died
/// left behind goes while the lock is held shared, when no editor can hold it,
/// so no caller ever finds the lock held beside a dead editor's record.
fn take(project: &Path) -> Result<FileLock, EditorLockError> {
    let io_error = |error| EditorLockError::IO {
        project: project.to_path_buf(),
        error,
    };
    let path = lock_path(project);
    let open = || {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(&path)
            .map_err(io_error)
    };
    fs::create_dir_all(editor_dir(project)).map_err(io_error)?;
    let deadline = Instant::now() + RECORD_WAIT;
    loop {
        match FileLock::try_lock_shared(open()?) {
            Ok(look) => {
                remove_record(&record_path(project)).map_err(io_error)?;
                drop(look);
                match FileLock::try_lock(open()?) {
                    Ok(lock) => return Ok(lock),
                    Err(TryLockError::WouldBlock(_)) => {}
                    Err(TryLockError::IO(error)) => return Err(io_error(error)),
                }
            }
            Err(TryLockError::WouldBlock(_)) => {
                let record = read_record(&record_path(project));
                if record.is_some() || Instant::now() >= deadline {
                    return Err(EditorLockError::AlreadyOpen {
                        project: project.to_path_buf(),
                        editor: OpenEditor { record },
                    });
                }
            }
            Err(TryLockError::IO(error)) => return Err(io_error(error)),
        }
        thread::sleep(LOOK_INTERVAL);
    }
}

/// The lock an editor process holds as it opens, replaces and closes its
/// project, and the endpoint it answers on. Clones share both.
#[derive(Clone, Debug)]
pub struct EditorPresence {
    state: Arc<Mutex<PresenceState>>,
}

#[derive(Debug)]
struct PresenceState {
    mode: HostMode,
    endpoint: Option<EditorEndpoint>,
    lock: Option<EditorLock>,
}

impl PresenceState {
    fn publish(&self) -> io::Result<()> {
        match &self.lock {
            Some(lock) => lock.write_record(self.endpoint.as_ref()),
            None => Ok(()),
        }
    }
}

impl EditorPresence {
    /// The presence of an editor with no project open.
    pub fn new(mode: HostMode) -> Self {
        Self {
            state: Arc::new(Mutex::new(PresenceState {
                mode,
                endpoint: None,
                lock: None,
            })),
        }
    }

    /// The presence of an editor that is about to open `project`, whose lock
    /// it holds from here on.
    pub fn open(project: &Path, mode: HostMode) -> Result<Self, EditorLockError> {
        let presence = Self::new(mode);
        presence.state().lock = Some(EditorLock::acquire(project, mode)?);
        Ok(presence)
    }

    /// Take the lock of `project`, which this editor means to open in place of
    /// the one it has open. `None` when that is the same project.
    pub fn claim(&self, project: &Path) -> Result<Option<EditorLock>, EditorLockError> {
        let mode = {
            let state = self.state();
            if let Some(held) = &state.lock
                && project.canonicalize().is_ok_and(|project| project == held.project)
            {
                return Ok(None);
            }
            state.mode
        };
        EditorLock::acquire(project, mode).map(Some)
    }

    /// Hold `lock` in place of the lock held so far, which is released once
    /// the record of the new project names this editor's endpoint. The locks
    /// change hands even when writing the record fails.
    pub fn hold(&self, lock: EditorLock) -> io::Result<()> {
        let mut state = self.state();
        let previous = state.lock.replace(lock);
        let published = state.publish();
        drop(previous);
        published
    }

    /// Release the lock, for an editor whose project did not open.
    pub fn release(&self) {
        self.state().lock = None;
    }

    /// Record that this editor answers on `endpoint`, or that it no longer
    /// answers.
    pub fn answer_on(&self, endpoint: Option<EditorEndpoint>) -> io::Result<()> {
        let mut state = self.state();
        state.endpoint = endpoint;
        state.publish()
    }

    fn state(&self) -> MutexGuard<'_, PresenceState> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[cfg(test)]
#[path = "tests/editor_lock.rs"]
mod tests;
