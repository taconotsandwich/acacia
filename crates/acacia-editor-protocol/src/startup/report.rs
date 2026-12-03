//! The editor's side of a start: it keeps the snapshot on disk, and holds the
//! lock that tells launchers it is running.

use std::ffi::OsString;
use std::fs::{self, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use acacia_file_lock::{FileLock, TryLockError};

use super::snapshot::StartupSnapshot;
use super::{StartupEvent, StartupFiles, unix_now_ms};

/// The least time between two writes for items alone. Steps and verdicts are
/// never held back.
const ITEM_INTERVAL: Duration = Duration::from_millis(50);

/// Reports one start of the editor. It holds the editor lock while it lives,
/// so it should live as long as the editor.
pub struct StartupReport {
    writer: Option<Writer>,
}

struct Writer {
    shared: Arc<Shared>,
    flusher: Option<JoinHandle<()>>,
    // Declared last: it drops after the flusher wrote its last item.
    _lock: FileLock,
}

struct Shared {
    files: StartupFiles,
    state: Mutex<State>,
    wake: Condvar,
}

struct State {
    snapshot: StartupSnapshot,
    /// An item came in that is not on disk yet.
    pending: bool,
    last_write: Option<Instant>,
    closed: bool,
    /// A write failed and was logged; later failures are not.
    warned: bool,
}

impl StartupReport {
    /// A report that writes nothing and takes no lock.
    pub fn disabled() -> Self {
        Self { writer: None }
    }

    /// A report on the start of the editor `pid`, kept in `files`. It takes
    /// the editor lock, and fails when another editor holds it: waiting would
    /// stall this start for that editor's whole life.
    pub fn to_dir(files: StartupFiles, pid: u32) -> io::Result<Self> {
        fs::create_dir_all(files.dir())?;
        let lock = take_lock(&files.lock())?;
        let shared = Arc::new(Shared {
            files,
            state: Mutex::new(State {
                snapshot: StartupSnapshot::new(pid, unix_now_ms()),
                pending: false,
                last_write: None,
                closed: false,
                warned: false,
            }),
            wake: Condvar::new(),
        });
        let flusher = thread::Builder::new().name("startup-report".into()).spawn({
            let shared = Arc::clone(&shared);
            move || flush(&shared)
        })?;
        Ok(Self {
            writer: Some(Writer {
                shared,
                flusher: Some(flusher),
                _lock: lock,
            }),
        })
    }

    /// Take `event`. A step or the verdict is on disk when this returns, and
    /// an item within [`ITEM_INTERVAL`]; the last item before a silence is
    /// always written. Ready also keeps the snapshot as the last start that
    /// opened. Nothing is taken after the first verdict. The editor never
    /// waits on its launcher: a write that fails is logged once, and the
    /// start goes on.
    pub fn record(&self, event: StartupEvent) {
        let Some(writer) = &self.writer else {
            return;
        };
        let shared = &writer.shared;
        let item = matches!(event, StartupEvent::Item { .. });
        let ready = matches!(event, StartupEvent::Ready);
        let mut state = shared.lock();
        if !state.snapshot.apply(event, unix_now_ms()) {
            return;
        }
        if item {
            state.pending = true;
            shared.wake.notify_one();
        } else {
            state.pending = false;
            shared.write(&mut state, ready);
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.shared.lock().closed = true;
        self.shared.wake.notify_one();
        if let Some(flusher) = self.flusher.take() {
            let _ = flusher.join();
        }
    }
}

impl Shared {
    fn lock(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn write(&self, state: &mut State, ready: bool) {
        let mut written = write_atomically(&self.files.current(), &state.snapshot);
        if ready && written.is_ok() {
            written = write_atomically(&self.files.last(), &state.snapshot);
        }
        state.last_write = Some(Instant::now());
        if let Err(error) = written
            && !state.warned
        {
            state.warned = true;
            tracing::warn!(
                %error,
                dir = %self.files.dir().display(),
                "could not write the editor startup snapshot"
            );
        }
    }
}

/// Write each pending item once [`ITEM_INTERVAL`] has passed since the last
/// write, and the last one at once when the report closes.
fn flush(shared: &Shared) {
    let mut state = shared.lock();
    loop {
        if state.pending {
            if let Some(wait) = item_wait(state.last_write, Instant::now(), state.closed) {
                state = shared
                    .wake
                    .wait_timeout(state, wait)
                    .unwrap_or_else(PoisonError::into_inner)
                    .0;
                continue;
            }
            state.pending = false;
            shared.write(&mut state, false);
        } else if state.closed {
            return;
        } else {
            state = shared.wake.wait(state).unwrap_or_else(PoisonError::into_inner);
        }
    }
}

/// How long a pending item waits before it is written: until
/// [`ITEM_INTERVAL`] has passed since the last write, and not at all once the
/// report is closing.
fn item_wait(last_write: Option<Instant>, now: Instant, closed: bool) -> Option<Duration> {
    if closed {
        return None;
    }
    let due = last_write? + ITEM_INTERVAL;
    (due > now).then(|| due - now)
}

/// Write `snapshot` to a file beside `path` and rename it over `path`, so a
/// reader sees the old snapshot or the new one and never part of one.
fn write_atomically(path: &Path, snapshot: &StartupSnapshot) -> io::Result<()> {
    let mut temporary = OsString::from(path.as_os_str());
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, serde_json::to_vec(snapshot)?)?;
    fs::rename(&temporary, path)
}

/// Take the editor lock at `path`. A launcher's probe holds it shared for an
/// instant, so a shared holder is waited out; an exclusive one is another
/// editor.
fn take_lock(path: &Path) -> io::Result<FileLock> {
    let open = || {
        OpenOptions::new()
            .read(true)
            .write(true)
            .create(true)
            .truncate(false)
            .open(path)
    };
    let file = match FileLock::try_lock(open()?) {
        Ok(lock) => return Ok(lock),
        Err(TryLockError::WouldBlock(file)) => file,
        Err(TryLockError::Error(error)) => return Err(error),
    };
    match FileLock::try_lock_shared(file) {
        Ok(probe) => drop(probe),
        Err(TryLockError::WouldBlock(_)) => {
            return Err(io::Error::new(
                io::ErrorKind::WouldBlock,
                "another editor holds the startup lock of this project",
            ));
        }
        Err(TryLockError::Error(error)) => return Err(error),
    }
    FileLock::lock(open()?)
}

#[cfg(test)]
#[path = "../tests/startup/report.rs"]
mod tests;
