//! The editor's side of a start: it keeps the snapshot on disk.

use std::ffi::OsString;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex, MutexGuard, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use serde::Serialize;

use super::snapshot::StartupSnapshot;
use super::{StartupEvent, StartupFiles, unix_now_ms};

/// The least time between two writes for items alone. Steps and verdicts are
/// never held back.
const ITEM_INTERVAL: Duration = Duration::from_millis(50);

/// Reports one start of the editor.
pub struct StartupReport {
    writer: Option<Writer>,
}

struct Writer {
    shared: Arc<Shared>,
    flusher: Option<JoinHandle<()>>,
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
    /// A report that writes nothing.
    pub fn disabled() -> Self {
        Self { writer: None }
    }

    /// A report on the start of the editor `pid`, kept in `files`.
    pub fn to_dir(files: StartupFiles, pid: u32) -> io::Result<Self> {
        fs::create_dir_all(files.dir())?;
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

/// Write `value` as JSON to a file beside `path` and rename it over `path`, so
/// a reader sees the old value or the new one and never part of one.
pub(crate) fn write_atomically(path: &Path, value: &impl Serialize) -> io::Result<()> {
    let mut temporary = OsString::from(path.as_os_str());
    temporary.push(".tmp");
    let temporary = PathBuf::from(temporary);
    fs::write(&temporary, serde_json::to_vec(value)?)?;
    fs::rename(&temporary, path)
}

#[cfg(test)]
#[path = "../tests/startup/report.rs"]
mod tests;
