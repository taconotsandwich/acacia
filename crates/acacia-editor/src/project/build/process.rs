use std::process::{Child, Command, Output, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use crate::project::EditorProjectError;

/// Cooperative + forceful cancellation handle for a running build, shared
/// between a worker thread and the UI side that can request cancellation.
///
/// The runner parks the currently-live child in this handle. `cancel()` sets an
/// atomic flag and kills that child's process group, so a cancel that lands
/// mid-build does not wait for the external process to finish naturally.
#[derive(Clone, Debug, Default)]
pub struct BuildCancelHandle {
    requested: Arc<AtomicBool>,
    pub(in crate::project) child: Arc<Mutex<Option<Child>>>,
}

impl BuildCancelHandle {
    /// Fresh handle for a build that has not been cancelled.
    pub fn new() -> Self {
        Self::default()
    }

    /// A handle that is cancelled once `requested` is set, as its owner sets
    /// it. The build kills its live child on noticing the flag.
    pub fn with_flag(requested: Arc<AtomicBool>) -> Self {
        Self {
            requested,
            child: Arc::default(),
        }
    }

    /// Whether cancellation has been requested. Workers check this between
    /// stages to abort before launching the next external process.
    pub fn is_cancelled(&self) -> bool {
        self.requested.load(Ordering::SeqCst)
    }

    pub(in crate::project) fn cancellation_flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.requested)
    }

    /// Mark cancellation requested and kill the live child, if any. Safe to call
    /// from a thread other than the worker, and idempotent.
    pub fn cancel(&self) {
        self.requested.store(true, Ordering::SeqCst);
        if let Ok(mut guard) = self.child.lock()
            && let Some(child) = guard.as_mut()
        {
            kill_process_group(child.id());
            let _ = child.kill();
        }
    }

    /// Park `child` in the shared slot so [`Self::cancel`] can reach it. Honors
    /// a cancel that landed between spawn and park by killing the child here.
    pub(in crate::project) fn park(&self, child: Child) -> Result<(), EditorProjectError> {
        let mut guard = self
            .child
            .lock()
            .map_err(|_| EditorProjectError::DotnetUnavailable("cancel handle poisoned".into()))?;
        *guard = Some(child);
        if self.requested.load(Ordering::SeqCst)
            && let Some(child) = guard.as_mut()
        {
            kill_process_group(child.id());
            let _ = child.kill();
        }
        Ok(())
    }

    /// Remove the parked child from the slot after it has exited.
    pub(in crate::project) fn unpark(&self) -> Option<Child> {
        self.child.lock().ok().and_then(|mut guard| guard.take())
    }
}

/// Put a build child in its own process group (Unix) before spawn, so cancel can
/// signal the whole tree, not just the direct child. No-op on non-Unix.
pub(in crate::project) fn isolate_process_group(command: &mut Command) {
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        command.process_group(0);
    }
    #[cfg(not(unix))]
    {
        let _ = command;
    }
}

/// Best-effort `SIGKILL` of the process group led by `pid` (Unix). Harmless if
/// the group is already gone. No-op on non-Unix.
fn kill_process_group(pid: u32) {
    #[cfg(unix)]
    {
        // SAFETY: negative pid targets the process group led by our child. The
        // child was spawned as a fresh group leader by isolate_process_group.
        unsafe {
            libc::kill(-(pid as i32), libc::SIGKILL);
        }
    }
    #[cfg(not(unix))]
    {
        let _ = pid;
    }
}

/// Spawn `command` with piped stdout/stderr, park its child in `cancel`, drain
/// the pipes on helper threads, and poll until it exits. This is the
/// cancellable replacement for `Command::output()`.
pub(in crate::project) fn run_cancellable_command(
    mut command: Command,
    cancel: &BuildCancelHandle,
    spawn_err: impl Fn(std::io::Error) -> EditorProjectError,
) -> Result<Output, EditorProjectError> {
    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    command.stdout(Stdio::piped()).stderr(Stdio::piped());
    isolate_process_group(&mut command);
    let mut child = command.spawn().map_err(&spawn_err)?;

    let stdout_pipe = child.stdout.take();
    let stderr_pipe = child.stderr.take();
    cancel.park(child)?;

    let stdout_buf = Arc::new(Mutex::new(Vec::new()));
    let stderr_buf = Arc::new(Mutex::new(Vec::new()));
    let stdout_reader = {
        let sink = Arc::clone(&stdout_buf);
        std::thread::spawn(move || drain_pipe_into(stdout_pipe, sink))
    };
    let stderr_reader = {
        let sink = Arc::clone(&stderr_buf);
        std::thread::spawn(move || drain_pipe_into(stderr_pipe, sink))
    };

    let mut killed = false;
    let status = loop {
        if !killed && cancel.is_cancelled() {
            cancel.cancel();
            killed = true;
        }
        let exited = {
            let mut guard = cancel
                .child
                .lock()
                .map_err(|_| EditorProjectError::DotnetUnavailable("cancel handle poisoned".into()))?;
            match guard.as_mut() {
                Some(child) => child.try_wait().map_err(&spawn_err)?,
                None => None,
            }
        };
        if let Some(status) = exited {
            break status;
        }
        std::thread::sleep(std::time::Duration::from_millis(15));
    };

    let _ = cancel.unpark();
    let reader_deadline = std::time::Duration::from_secs(2);
    let reader_start = std::time::Instant::now();
    while (!stdout_reader.is_finished() || !stderr_reader.is_finished()) && reader_start.elapsed() < reader_deadline {
        std::thread::sleep(std::time::Duration::from_millis(15));
    }
    if stdout_reader.is_finished() {
        let _ = stdout_reader.join();
    }
    if stderr_reader.is_finished() {
        let _ = stderr_reader.join();
    }
    let stdout = std::mem::take(&mut *stdout_buf.lock().unwrap_or_else(|err| err.into_inner()));
    let stderr = std::mem::take(&mut *stderr_buf.lock().unwrap_or_else(|err| err.into_inner()));

    if cancel.is_cancelled() {
        return Err(EditorProjectError::BuildCancelled);
    }

    Ok(Output { status, stdout, stderr })
}

fn drain_pipe_into<R: std::io::Read>(pipe: Option<R>, sink: Arc<Mutex<Vec<u8>>>) {
    if let Some(mut pipe) = pipe {
        let mut buf = [0u8; 8192];
        loop {
            match pipe.read(&mut buf) {
                Ok(0) | Err(_) => break,
                Ok(n) => match sink.lock() {
                    Ok(mut sink) => sink.extend_from_slice(&buf[..n]),
                    Err(_) => break,
                },
            }
        }
    }
}
