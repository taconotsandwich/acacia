mod capture;
mod command;
mod line_channel;
#[cfg(unix)]
mod standard_streams;
#[cfg(feature = "trace")]
mod trace;
mod trace_env;

pub use capture::{
    BoundedPipeCapture, BoundedPipeOutput, MAX_CAPTURE_BYTES_PER_STREAM, PipeCaptureError, display_output,
};
pub use command::{
    ProcessRunError, ProcessRunErrorKind, check_cancellation, lock_file, lock_file_shared, run_captured,
};
pub use line_channel::{
    LineChannel, LineChannelCleanup, LineChannelCleanupError, LineChannelError, MAX_LINE_FRAME_BYTES,
    MAX_STDERR_LINE_BYTES, MAX_STDERR_LINES, StderrLines,
};
#[cfg(unix)]
pub use standard_streams::{take_stdin, take_stdout};
#[cfg(feature = "trace")]
pub use trace::{TraceConfig, TraceGuard, TraceWriterLayer, finalize_trace, init_process_logging};
pub use trace_env::{TRACE_EPOCH_NS_ENV, TRACE_OUT_ENV, propagate_trace_env};

use std::{
    fmt, fs,
    io::{self, Read},
    path::{Path, PathBuf},
    process::{Child, Command},
    sync::atomic::{AtomicU64, Ordering},
    thread,
    time::{Duration, Instant},
};

#[cfg(unix)]
mod unix;
#[cfg(windows)]
mod windows;

#[cfg(unix)]
use unix::write_staged_executable;

/// Writes `contents` to `path` as an executable file, replacing what is there.
/// The file appears at `path` complete, synced and, on Unix, marked executable;
/// a write that fails leaves `path` as it was.
///
/// Executing a file that any process has open for writing fails with `ETXTBSY`
/// (`Text file busy`), and a child holds a copy of every descriptor its parent
/// had open when it forked, until it execs. So on Unix a process of its own
/// writes the file and has ended once this returns. This process never opens
/// the file for writing: no child it starts, in whatever way, can hold such a
/// copy, and the file can be run at once.
pub fn write_executable(path: &Path, mut contents: impl Read) -> io::Result<()> {
    static STAGED: AtomicU64 = AtomicU64::new(0);
    let mut staging = path.as_os_str().to_owned();
    staging.push(format!(
        ".{}-{}.tmp",
        std::process::id(),
        STAGED.fetch_add(1, Ordering::Relaxed)
    ));
    let staging = PathBuf::from(staging);
    write_staged_executable(&staging, &mut contents)
        .and_then(|()| fs::rename(&staging, path))
        .map_err(|error| {
            let _ = fs::remove_file(&staging);
            io::Error::new(error.kind(), format!("write {}: {error}", path.display()))
        })
}

#[cfg(not(unix))]
fn write_staged_executable(staging: &Path, contents: &mut impl Read) -> io::Result<()> {
    let mut file = fs::File::create(staging)?;
    io::copy(contents, &mut file)?;
    file.sync_all()
}

const SPAWN_ABORT_TIMEOUT: Duration = Duration::from_secs(5);
const SPAWN_ABORT_POLL: Duration = Duration::from_millis(10);

/// Whether a process ID still names a live process. Permission denial counts
/// as live so callers never discard a session they cannot inspect.
pub fn process_is_running(pid: u32) -> std::io::Result<bool> {
    if pid == 0 {
        return Ok(false);
    }
    #[cfg(unix)]
    {
        unix::process_is_running(pid)
    }
    #[cfg(windows)]
    {
        windows::process_is_running(pid)
    }
    #[cfg(not(any(unix, windows)))]
    {
        Err(std::io::Error::new(
            std::io::ErrorKind::Unsupported,
            "process queries are unavailable",
        ))
    }
}

#[cfg(all(test, any(unix, windows)))]
#[path = "tests/liveness.rs"]
mod liveness_tests;
#[cfg(all(test, feature = "trace"))]
#[path = "tests/trace.rs"]
mod trace_tests;

pub fn child_has_exited(child: &mut Child) -> std::io::Result<bool> {
    #[cfg(unix)]
    {
        unix::child_has_exited(child)
    }
    #[cfg(windows)]
    {
        windows::child_has_exited(child)
    }
    #[cfg(not(any(unix, windows)))]
    {
        child.try_wait().map(|status| status.is_some())
    }
}

pub fn wait_error_means_reaped(error: &std::io::Error) -> bool {
    #[cfg(unix)]
    {
        unix::wait_error_means_reaped(error)
    }
    #[cfg(not(unix))]
    {
        let _ = error;
        false
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessSpawnStage {
    Spawn,
    Containment,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum ProcessContainmentGuarantee {
    CompleteDescendantTree,
    ProcessGroupOnly,
}

impl fmt::Display for ProcessSpawnStage {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        formatter.write_str(match self {
            Self::Spawn => "spawn",
            Self::Containment => "containment",
        })
    }
}

#[derive(Debug, thiserror::Error)]
#[error("process {stage} failed: {source}; cleanup-complete={cleanup_complete}")]
pub struct ProcessSpawnError {
    stage: ProcessSpawnStage,
    #[source]
    source: std::io::Error,
    cleanup_complete: bool,
}

impl ProcessSpawnError {
    fn new(stage: ProcessSpawnStage, source: std::io::Error, cleanup_complete: bool) -> Self {
        Self {
            stage,
            source,
            cleanup_complete,
        }
    }

    #[must_use]
    pub const fn stage(&self) -> ProcessSpawnStage {
        self.stage
    }

    #[must_use]
    pub const fn cleanup_complete(&self) -> bool {
        self.cleanup_complete
    }

    #[must_use]
    pub fn into_source(self) -> std::io::Error {
        self.source
    }
}

#[derive(Debug)]
pub struct ProcessContainment {
    #[cfg(unix)]
    process_group: unix::ProcessGroup,
    /// Ends the group when this process ends. Declared after the group it
    /// names, and dropped without ending it.
    #[cfg(unix)]
    parent_watch: Option<unix::ParentWatch>,
    #[cfg(windows)]
    job: windows::Job,
}

impl ProcessContainment {
    #[must_use]
    pub const fn host_guarantee() -> Option<ProcessContainmentGuarantee> {
        #[cfg(unix)]
        {
            Some(unix::GUARANTEE)
        }
        #[cfg(windows)]
        {
            Some(windows::GUARANTEE)
        }
        #[cfg(not(any(unix, windows)))]
        {
            None
        }
    }

    fn prepare(command: &mut Command) {
        #[cfg(unix)]
        {
            unix::prepare(command);
        }
        #[cfg(windows)]
        {
            windows::prepare(command);
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = command;
        }
    }

    fn attach(child: &Child) -> std::io::Result<Self> {
        #[cfg(windows)]
        {
            Ok(Self {
                job: windows::Job::attach(child)?,
            })
        }
        #[cfg(unix)]
        {
            Ok(Self {
                process_group: unix::ProcessGroup::attach(child)?,
                parent_watch: None,
            })
        }
        #[cfg(not(any(unix, windows)))]
        {
            let _ = child;
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "process-tree containment requires Unix or Windows",
            ))
        }
    }

    pub fn spawn(command: &mut Command) -> Result<(Child, Self), ProcessSpawnError> {
        Self::prepare(command);
        let mut child = command
            .spawn()
            .map_err(|error| ProcessSpawnError::new(ProcessSpawnStage::Spawn, error, true))?;
        let containment = match Self::attach(&child) {
            Ok(containment) => containment,
            Err(error) => {
                let cleanup = abort_prepared_child(&mut child);
                return Err(ProcessSpawnError::new(
                    ProcessSpawnStage::Containment,
                    std::io::Error::new(
                        error.kind(),
                        format!(
                            "attach spawned process to containment: {error}; \
                             emergency cleanup: {}",
                            cleanup.detail
                        ),
                    ),
                    cleanup.complete,
                ));
            }
        };
        if let Err(error) = resume_prepared(&child) {
            let cleanup = abort_attached_child(&mut child, &containment);
            return Err(ProcessSpawnError::new(
                ProcessSpawnStage::Containment,
                std::io::Error::new(
                    error.kind(),
                    format!(
                        "resume contained process: {error}; emergency cleanup: {}",
                        cleanup.detail
                    ),
                ),
                cleanup.complete,
            ));
        }
        Ok((child, containment))
    }

    /// Start `command` as [`spawn`](Self::spawn) does, and have its tree end
    /// when this process ends, however it does: also when it is killed and
    /// runs no code of its own any more.
    ///
    /// On Windows every contained tree ends that way, because the job is closed
    /// with its last handle. On Unix a `sh` process watches for the end of
    /// this one and then kills the group, so a descendant that left the group
    /// stays, as it does for [`terminate`](Self::terminate). Dropping the
    /// containment ends the watch and leaves the tree running.
    pub fn spawn_bound_to_parent(command: &mut Command) -> Result<(Child, Self), ProcessSpawnError> {
        let (mut child, mut containment) = Self::spawn(command)?;
        #[cfg(unix)]
        match unix::ParentWatch::start(&containment.process_group) {
            Ok(watch) => containment.parent_watch = Some(watch),
            Err(error) => {
                let cleanup = abort_attached_child(&mut child, &containment);
                return Err(ProcessSpawnError::new(
                    ProcessSpawnStage::Containment,
                    std::io::Error::new(
                        error.kind(),
                        format!(
                            "watch for the end of this process: {error}; emergency cleanup: {}",
                            cleanup.detail
                        ),
                    ),
                    cleanup.complete,
                ));
            }
        }
        #[cfg(not(unix))]
        let _ = (&mut child, &mut containment);
        Ok((child, containment))
    }

    /// Asks the contained processes to end by themselves, and returns without
    /// waiting for them. A process may ignore the request, so a caller that
    /// needs them gone calls [`terminate`](Self::terminate) after a while. A
    /// tree that has already ended is no error.
    ///
    /// On Unix every process of the group gets `SIGTERM`: the group is not the
    /// terminal's, so a Ctrl-C there does not reach it.
    ///
    /// On Windows this sends nothing. A contained process shares the console
    /// of this one and gets its Ctrl-C there, and a request to one job alone
    /// does not exist: a console event goes to every process of a console
    /// process group, and a contained process has none of its own.
    pub fn request_stop(&self) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            self.process_group.request_stop()
        }
        #[cfg(windows)]
        {
            Ok(())
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "process-tree containment requires Unix or Windows",
            ))
        }
    }

    pub fn terminate(&self) -> std::io::Result<()> {
        #[cfg(unix)]
        {
            self.process_group.terminate()
        }
        #[cfg(windows)]
        {
            self.job.terminate()
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "process-tree containment requires Unix or Windows",
            ))
        }
    }

    pub fn is_empty(&self) -> std::io::Result<bool> {
        #[cfg(unix)]
        {
            self.process_group.is_empty()
        }
        #[cfg(windows)]
        {
            self.job.is_empty()
        }
        #[cfg(not(any(unix, windows)))]
        {
            Err(std::io::Error::new(
                std::io::ErrorKind::Unsupported,
                "process-tree containment requires Unix or Windows",
            ))
        }
    }
}

struct AbortReport {
    complete: bool,
    detail: String,
}

fn abort_prepared_child(child: &mut Child) -> AbortReport {
    #[cfg(unix)]
    let process_id = child.id();
    #[cfg(unix)]
    let containment_cleanup = unix::abort_prepared(child);
    #[cfg(not(unix))]
    let containment_cleanup: std::io::Result<()> = Ok(());
    let root_kill = child.kill();
    let root_reap = bounded_reap(child);
    #[cfg(unix)]
    let containment_empty = root_reap.complete && bounded_prepared_empty(process_id);
    #[cfg(windows)]
    let containment_empty = root_reap.complete;
    #[cfg(not(any(unix, windows)))]
    let containment_empty = false;
    AbortReport {
        complete: root_reap.complete && containment_empty,
        detail: format!(
            "containment={containment_cleanup:?}, root-kill={root_kill:?}, \
             root-reap={}, containment-empty={containment_empty}",
            root_reap.detail
        ),
    }
}

fn abort_attached_child(child: &mut Child, containment: &ProcessContainment) -> AbortReport {
    let containment_termination = containment.terminate();
    let root_kill = child.kill();
    let root_reap = bounded_reap(child);
    let containment_empty = root_reap.complete && bounded_containment_empty(containment);
    AbortReport {
        complete: root_reap.complete && containment_empty,
        detail: format!(
            "containment-termination={containment_termination:?}, root-kill={root_kill:?}, \
             root-reap={}, containment-empty={containment_empty}",
            root_reap.detail
        ),
    }
}

fn bounded_reap(child: &mut Child) -> AbortReport {
    let deadline = Instant::now() + SPAWN_ABORT_TIMEOUT;
    loop {
        match child_has_exited(child) {
            Ok(true) => {
                let result = child.wait();
                let complete = result.is_ok() || result.as_ref().is_err_and(wait_error_means_reaped);
                return AbortReport {
                    complete,
                    detail: format!("{result:?}"),
                };
            }
            Ok(false) if Instant::now() < deadline => thread::sleep(SPAWN_ABORT_POLL),
            Ok(false) => {
                return AbortReport {
                    complete: false,
                    detail: "root did not exit before the abort deadline".to_owned(),
                };
            }
            Err(error) if wait_error_means_reaped(&error) => {
                return AbortReport {
                    complete: true,
                    detail: format!("already reaped: {error}"),
                };
            }
            Err(error) => {
                return AbortReport {
                    complete: false,
                    detail: format!("exit probe failed: {error}"),
                };
            }
        }
    }
}

fn bounded_containment_empty(containment: &ProcessContainment) -> bool {
    let deadline = Instant::now() + SPAWN_ABORT_TIMEOUT;
    loop {
        match containment.is_empty() {
            Ok(true) => return true,
            Ok(false) if Instant::now() < deadline => {
                // A child forked while its group was being killed can miss
                // the signal (macOS lets that fork complete), so terminate
                // again until nothing is left.
                let _ = containment.terminate();
                thread::sleep(SPAWN_ABORT_POLL);
            }
            Ok(false) | Err(_) => return false,
        }
    }
}

#[cfg(unix)]
fn bounded_prepared_empty(process_id: u32) -> bool {
    let deadline = Instant::now() + SPAWN_ABORT_TIMEOUT;
    loop {
        match unix::prepared_is_empty(process_id) {
            Ok(true) => return true,
            Ok(false) if Instant::now() < deadline => thread::sleep(SPAWN_ABORT_POLL),
            Ok(false) | Err(_) => return false,
        }
    }
}

fn resume_prepared(child: &Child) -> std::io::Result<()> {
    #[cfg(windows)]
    {
        windows::resume_prepared(child)
    }
    #[cfg(not(windows))]
    {
        let _ = child;
        Ok(())
    }
}

impl ProcessContainment {
    /// Whether every contained process that still runs has one of `programs`
    /// as the file name of its executable. One that cannot be told answers no.
    pub(crate) fn holds_only(&self, programs: &[&str]) -> bool {
        if programs.is_empty() {
            return false;
        }
        #[cfg(unix)]
        {
            self.process_group.holds_only(programs)
        }
        #[cfg(windows)]
        {
            self.job.holds_only(programs)
        }
        #[cfg(not(any(unix, windows)))]
        {
            false
        }
    }

    pub(crate) fn describe_remaining(&self) -> String {
        #[cfg(unix)]
        {
            self.process_group.describe_remaining()
        }
        #[cfg(windows)]
        {
            self.job.describe_remaining()
        }
        #[cfg(not(any(unix, windows)))]
        {
            "unsupported".to_owned()
        }
    }
}
