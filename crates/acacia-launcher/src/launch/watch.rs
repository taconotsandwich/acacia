//! Following an editor's start from the snapshot it keeps, and the editor
//! after it.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom};
use std::path::Path;
use std::process::{Child, ExitStatus};
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use acacia_editor_protocol::editor_lock::find_editor;
use acacia_editor_protocol::startup::snapshot::StartupVerdict;
use acacia_editor_protocol::startup::{SnapshotError, StartupFiles, unix_now_ms};

use super::progress::{OpeningOutcome, OpeningProgress};

/// How often the snapshot is read while the editor starts.
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// The longest the launcher goes without a wake while the editor starts, so
/// the time it shows keeps moving when the editor is quiet.
const WAKE_INTERVAL: Duration = Duration::from_secs(1);

/// How long the snapshot may stay unreadable before the launcher says so.
const READ_ERROR_GRACE: Duration = Duration::from_secs(2);

/// How often the editor is checked for its exit once its start ended.
const EXIT_POLL_INTERVAL: Duration = Duration::from_millis(250);

/// How many lines of the log an editor that exited shows.
pub(crate) const LOG_TAIL_LINES: usize = 20;

/// The most of the log read for its tail.
const LOG_TAIL_BYTES: u64 = 64 * 1024;

/// The editor being followed: one this launcher started, or any other, known
/// by the project lock it holds.
pub enum EditorProcess {
    Spawned(Child),
    Attached,
}

/// Where an editor reports, and what the launcher can see of it.
pub struct Followed<'a> {
    /// The project the editor opens.
    pub project: &'a Path,
    pub files: &'a StartupFiles,
    /// The log the editor writes to, and where this start begins in it.
    pub log: &'a Path,
    pub log_start: u64,
    /// Set to stop an editor this launcher started.
    pub stop: &'a AtomicBool,
    pub progress: &'a Mutex<OpeningProgress>,
    pub wake: &'a dyn Fn(),
}

/// Follow the start of `editor` until it ends, keeping the progress current
/// and waking whenever it changes, and at least every [`WAKE_INTERVAL`]. There
/// is no time limit: a start is followed while the editor runs.
pub fn follow_start(followed: &Followed<'_>, editor: &mut EditorProcess) -> OpeningOutcome {
    let mut unreadable_since = None;
    let mut woken = Instant::now();
    loop {
        if followed.stop.load(Ordering::Relaxed) && matches!(editor, EditorProcess::Spawned(_)) {
            // A stop before the first read still ends on the step the editor
            // was on.
            let _ = read(followed, editor, &mut unreadable_since);
            if let EditorProcess::Spawned(child) = editor {
                let _ = child.kill();
                let _ = child.wait();
            }
            return end(followed, OpeningOutcome::Cancelled);
        }
        let (changed, outcome) = read(followed, editor, &mut unreadable_since);
        if let Some(outcome) = outcome {
            return end(followed, outcome);
        }
        match exit(editor, followed.project) {
            Ok(None) => {}
            // The verdict is written before the editor exits, so one last
            // read settles the race between that write and the exit.
            Ok(Some(status)) => {
                let outcome = read(followed, editor, &mut unreadable_since)
                    .1
                    .unwrap_or_else(|| exited(followed, status.map(describe)));
                followed.progress.lock().unwrap().exited = true;
                return end(followed, outcome);
            }
            Err(error) => {
                return end(
                    followed,
                    OpeningOutcome::Unfollowable {
                        reason: format!("could not watch the editor process: {error}"),
                    },
                );
            }
        }
        if changed || woken.elapsed() >= WAKE_INTERVAL {
            (followed.wake)();
            woken = Instant::now();
        }
        std::thread::sleep(POLL_INTERVAL);
    }
}

/// Wait for the editor of `project`, whose start ended, to exit, and say how
/// it did when it did not exit cleanly. Setting `stop` stops an editor this
/// launcher started, which is no crash; neither is an exit the launcher cannot
/// see.
pub fn wait_exit(project: &Path, editor: &mut EditorProcess, stop: &AtomicBool) -> Option<String> {
    loop {
        if stop.load(Ordering::Relaxed)
            && let EditorProcess::Spawned(child) = editor
        {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        match exit(editor, project) {
            Ok(None) => {}
            Ok(Some(status)) => {
                return status.filter(|status| !status.success()).map(describe);
            }
            Err(_) => return None,
        }
        std::thread::sleep(EXIT_POLL_INTERVAL);
    }
}

/// Read the snapshot into the progress. Says whether it changed, and how the
/// start ended when the snapshot shows that.
fn read(
    followed: &Followed<'_>,
    editor: &EditorProcess,
    unreadable_since: &mut Option<Instant>,
) -> (bool, Option<OpeningOutcome>) {
    let snapshot = match followed.files.read_current() {
        Ok(snapshot) => snapshot,
        Err(SnapshotError::Parse(error)) => {
            return (
                true,
                Some(OpeningOutcome::Unfollowable {
                    reason: format!("the editor's startup snapshot cannot be read: {error}"),
                }),
            );
        }
        Err(SnapshotError::IO(error)) => {
            let since = unreadable_since.get_or_insert_with(Instant::now);
            let mut progress = followed.progress.lock().unwrap();
            if since.elapsed() >= READ_ERROR_GRACE && progress.read_error.is_none() {
                progress.read_error = Some(error.to_string());
                return (true, None);
            }
            return (false, None);
        }
    };
    *unreadable_since = None;
    let mut progress = followed.progress.lock().unwrap();
    let mut changed = progress.read_error.take().is_some();
    let Some(snapshot) = snapshot else {
        return (changed, None);
    };
    if let EditorProcess::Spawned(child) = editor
        && snapshot.pid != child.id()
    {
        return (
            true,
            Some(OpeningOutcome::Unfollowable {
                reason: format!(
                    "another editor (process {}) is reporting for this project",
                    snapshot.pid
                ),
            }),
        );
    }
    let outcome = snapshot.verdict.as_ref().map(|verdict| match verdict {
        StartupVerdict::Ready { .. } => OpeningOutcome::Ready,
        StartupVerdict::Failed { reason, .. } => OpeningOutcome::Failed { reason: reason.clone() },
    });
    if progress.snapshot.as_ref() != Some(&snapshot) {
        progress.snapshot = Some(snapshot);
        changed = true;
    }
    (changed, outcome)
}

/// How the editor exited, once it has: the outer `None` while it runs, the
/// inner one for an exit whose status the launcher cannot see. The launcher
/// sees how an editor it started exited; any other it sees only by the lock of
/// `project` it frees.
fn exit(editor: &mut EditorProcess, project: &Path) -> io::Result<Option<Option<ExitStatus>>> {
    Ok(match editor {
        EditorProcess::Spawned(child) => child.try_wait()?.map(Some),
        // A probe that fails cannot tell, so the editor counts as running.
        EditorProcess::Attached => match find_editor(project) {
            Ok(None) => Some(None),
            Ok(Some(_)) | Err(_) => None,
        },
    })
}

/// How a process exited: its exit code, or the signal that ended it.
pub(crate) fn describe(status: ExitStatus) -> String {
    #[cfg(unix)]
    if let Some(signal) = std::os::unix::process::ExitStatusExt::signal(&status) {
        return format!("signal {signal}");
    }
    status
        .code()
        .map_or_else(|| status.to_string(), |code| format!("code {code}"))
}

fn exited(followed: &Followed<'_>, status: Option<String>) -> OpeningOutcome {
    let during = followed
        .progress
        .lock()
        .unwrap()
        .snapshot
        .as_ref()
        .and_then(|snapshot| snapshot.running())
        .map(|step| step.step);
    OpeningOutcome::Exited {
        status,
        during,
        log_tail: log_tail(followed.log, followed.log_start, LOG_TAIL_LINES),
    }
}

/// Record how the start ended. A start that ended without a verdict stops
/// the clock of the step it was on.
fn end(followed: &Followed<'_>, outcome: OpeningOutcome) -> OpeningOutcome {
    let mut progress = followed.progress.lock().unwrap();
    if let Some(snapshot) = &mut progress.snapshot
        && snapshot.verdict.is_none()
    {
        snapshot.end(unix_now_ms());
    }
    if outcome == OpeningOutcome::Cancelled {
        progress.exited = true;
    }
    progress.outcome = Some(outcome.clone());
    outcome
}

/// The last `lines` lines of the log at `path` written from `start` on. An
/// unreadable log has none.
pub(crate) fn log_tail(path: &Path, start: u64, lines: usize) -> Vec<String> {
    let read = || -> io::Result<String> {
        let mut file = File::open(path)?;
        let length = file.metadata()?.len();
        let from = start.max(length.saturating_sub(LOG_TAIL_BYTES));
        file.seek(SeekFrom::Start(from))?;
        let mut bytes = Vec::new();
        file.read_to_end(&mut bytes)?;
        let mut text = String::from_utf8_lossy(&bytes).into_owned();
        // A read that starts inside a line drops what it has of that line.
        if from > start
            && let Some(first_end) = text.find('\n')
        {
            text.drain(..=first_end);
        }
        Ok(text)
    };
    let text = read().unwrap_or_default();
    let all: Vec<&str> = text.lines().collect();
    all[all.len().saturating_sub(lines)..]
        .iter()
        .map(|line| (*line).to_owned())
        .collect()
}

#[cfg(test)]
#[path = "../tests/launch/watch/mod.rs"]
mod tests;
