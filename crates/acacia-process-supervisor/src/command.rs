use std::{
    fs::File,
    process::{Child, Command, ExitStatus, Output},
    thread,
    time::{Duration, Instant},
};

use acacia_file_lock::{FileLock, TryLockError};

use crate::{
    BoundedPipeCapture, BoundedPipeOutput, ProcessContainment, abort_attached_child, bounded_containment_empty,
    display_output,
};

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const DESCENDANT_EXIT_GRACE: Duration = Duration::from_millis(250);

pub fn check_cancellation(
    description: &str,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<(), ProcessRunError> {
    match interrupted(deadline, should_cancel) {
        Some(kind) => Err(failure(kind, description, true, None)),
        None => Ok(()),
    }
}

/// Acquire a build/publication lock within the same budget as its subprocesses.
pub fn lock_file(
    file: File,
    description: &str,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<FileLock, ProcessRunError> {
    wait_for_lock(file, FileLock::try_lock, description, deadline, should_cancel)
}

/// Acquire a lock that other shared holders keep at the same time, within the
/// same budget as [`lock_file`].
pub fn lock_file_shared(
    file: File,
    description: &str,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<FileLock, ProcessRunError> {
    wait_for_lock(file, FileLock::try_lock_shared, description, deadline, should_cancel)
}

fn wait_for_lock(
    mut file: File,
    try_lock: fn(File) -> Result<FileLock, TryLockError>,
    description: &str,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Result<FileLock, ProcessRunError> {
    loop {
        check_cancellation(description, deadline, should_cancel)?;
        match try_lock(file) {
            Ok(lock) => return Ok(lock),
            Err(TryLockError::WouldBlock(waiting)) => {
                file = waiting;
                thread::sleep(POLL_INTERVAL);
            }
            Err(TryLockError::IO(error)) => {
                return Err(failure(
                    ProcessRunErrorKind::Wait,
                    &format!("{description}: {error}"),
                    true,
                    None,
                ));
            }
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ProcessRunErrorKind {
    Canceled,
    Deadline,
    Spawn,
    Capture,
    Wait,
    Descendants,
}

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize, thiserror::Error)]
#[serde(deny_unknown_fields)]
#[error(
    "{message}; cleanup-complete={cleanup_complete}; stdout: {}; stderr: {}",
    display_output(stdout),
    display_output(stderr)
)]
pub struct ProcessRunError {
    pub kind: ProcessRunErrorKind,
    /// Whether the contained processes exited and output readers finished.
    pub cleanup_complete: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    message: String,
}

impl ProcessRunError {
    /// Preserve a failed cleanup reported by an existing process owner.
    pub fn cleanup_failure(description: &str, detail: &str) -> Self {
        Self {
            kind: ProcessRunErrorKind::Descendants,
            cleanup_complete: false,
            stdout: Vec::new(),
            stderr: detail.as_bytes().to_vec(),
            message: description.to_owned(),
        }
    }
}

/// Run one contained command, capturing bounded output and checking a shared
/// absolute deadline and cancellation throughout execution. With no deadline,
/// ordinary builds retain unlimited execution time; cleanup remains bounded.
///
/// A descendant that outlives the command fails the run with
/// [`ProcessRunErrorKind::Descendants`]. `helpers` names the programs, by the
/// file name of their executable, that a tool starts to outlive it, such as a
/// telemetry uploader: when only those are left, they are ended and the
/// command's own output is the answer.
pub fn run_captured(
    command: &mut Command,
    description: &str,
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
    helpers: &[&str],
) -> Result<Output, ProcessRunError> {
    if let Some(kind) = interrupted(deadline, should_cancel) {
        return Err(failure(kind, description, true, None));
    }
    BoundedPipeCapture::configure(command);
    let (mut child, containment) = ProcessContainment::spawn(command).map_err(|error| {
        let cleanup_complete = error.cleanup_complete();
        let stage = error.stage();
        failure(
            ProcessRunErrorKind::Spawn,
            &format!("{description}: process {stage} failed: {}", error.into_source()),
            cleanup_complete,
            None,
        )
    })?;
    let mut capture = match BoundedPipeCapture::attach(&mut child, description) {
        Ok(capture) => capture,
        Err(error) => {
            let cleanup = abort_attached_child(&mut child, &containment);
            return Err(failure(
                ProcessRunErrorKind::Capture,
                &format!("{error}; cleanup: {}", cleanup.detail),
                cleanup.complete,
                None,
            ));
        }
    };
    loop {
        if let Some(kind) = interrupted(deadline, should_cancel) {
            return Err(abort(&mut child, &containment, capture, kind, description));
        }
        if let Some(detail) = capture.poll_issue(description) {
            return Err(abort(
                &mut child,
                &containment,
                capture,
                ProcessRunErrorKind::Capture,
                &detail,
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let grace = Instant::now() + DESCENDANT_EXIT_GRACE;
                let descendants = loop {
                    match containment.is_empty() {
                        Ok(true) => break None,
                        Ok(false) if Instant::now() < grace && interrupted(deadline, should_cancel).is_none() => {
                            thread::sleep(POLL_INTERVAL);
                        }
                        result => break Some(result),
                    }
                };
                if let Some(result) = descendants {
                    let only_helpers = containment.holds_only(helpers);
                    let remaining = containment.describe_remaining();
                    let terminate = containment.terminate();
                    let empty = bounded_containment_empty(&containment);
                    let finished = capture.finish(description);
                    if only_helpers && terminate.is_ok() && empty {
                        return completed(status, finished, description);
                    }
                    let detail = format!(
                        "{description}: root exited while descendant processes remained; \
                        inspect={result:?}; remaining=[{remaining}]; \
                        forced containment termination={terminate:?}; containment-empty={empty}"
                    );
                    return Err(failure(
                        ProcessRunErrorKind::Descendants,
                        &detail,
                        terminate.is_ok() && empty && finished.cleanup_complete,
                        Some(finished),
                    ));
                }
                return completed(status, capture.finish(description), description);
            }
            Ok(None) => thread::sleep(deadline.map_or(POLL_INTERVAL, |end| {
                POLL_INTERVAL.min(end.saturating_duration_since(Instant::now()))
            })),
            Err(error) => {
                return Err(abort(
                    &mut child,
                    &containment,
                    capture,
                    ProcessRunErrorKind::Wait,
                    &format!("{description}: query child status: {error}"),
                ));
            }
        }
    }
}

fn completed(status: ExitStatus, finished: BoundedPipeOutput, description: &str) -> Result<Output, ProcessRunError> {
    if !finished.issues.is_empty() {
        return Err(failure(
            ProcessRunErrorKind::Capture,
            description,
            finished.cleanup_complete,
            Some(finished),
        ));
    }
    Ok(Output {
        status,
        stdout: finished.stdout,
        stderr: finished.stderr,
    })
}

fn interrupted(
    deadline: Option<Instant>,
    should_cancel: &(dyn Fn() -> bool + Send + Sync),
) -> Option<ProcessRunErrorKind> {
    if should_cancel() {
        Some(ProcessRunErrorKind::Canceled)
    } else if deadline.is_some_and(|end| Instant::now() >= end) {
        Some(ProcessRunErrorKind::Deadline)
    } else {
        None
    }
}

fn abort(
    child: &mut Child,
    containment: &ProcessContainment,
    capture: BoundedPipeCapture,
    kind: ProcessRunErrorKind,
    description: &str,
) -> ProcessRunError {
    let cleanup = abort_attached_child(child, containment);
    let finished = capture.finish(description);
    failure(
        kind,
        &format!("{description}; cleanup: {}", cleanup.detail),
        cleanup.complete && finished.cleanup_complete,
        Some(finished),
    )
}

fn failure(
    kind: ProcessRunErrorKind,
    description: &str,
    cleanup_complete: bool,
    output: Option<BoundedPipeOutput>,
) -> ProcessRunError {
    let mut message = match kind {
        ProcessRunErrorKind::Canceled => format!("{description}: canceled"),
        ProcessRunErrorKind::Deadline => format!("{description}: timed out at process deadline"),
        _ => description.to_owned(),
    };
    let (stdout, stderr) = if let Some(output) = output {
        if !output.issues.is_empty() {
            message.push_str(&format!("; capture: {}", output.issues.join("; ")));
        }
        (output.stdout, output.stderr)
    } else {
        (Vec::new(), Vec::new())
    };
    ProcessRunError {
        kind,
        cleanup_complete,
        stdout,
        stderr,
        message,
    }
}

#[cfg(test)]
#[path = "tests/command.rs"]
mod tests;

#[cfg(test)]
#[path = "tests/lock.rs"]
mod lock_tests;
