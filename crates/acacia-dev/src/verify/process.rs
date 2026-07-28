use std::{
    io::{self, Read, Seek, Write},
    ops::{Deref, DerefMut},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{Mutex, MutexGuard, TryLockError},
    thread,
    time::{Duration, Instant},
};

use wait_timeout::ChildExt;

#[cfg(unix)]
#[path = "process_unix.rs"]
mod unix;

const PROCESS_SLOT_POLL_INTERVAL: Duration = Duration::from_millis(5);
const PROCESS_WAIT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const PROCESS_CLEANUP_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const VERIFIER_HELPER_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
struct ProcessSupervisorState {
    occupied: bool,
    tainted: Option<String>,
}

static PROCESS_SUPERVISOR: Mutex<ProcessSupervisorState> = Mutex::new(ProcessSupervisorState {
    occupied: false,
    tainted: None,
});

struct ProcessSlot {
    released: bool,
}

enum SlotClaim {
    Acquired,
    Occupied,
    Tainted(String),
}

impl ProcessSlot {
    fn acquire(deadline: Instant) -> io::Result<Self> {
        loop {
            if Instant::now() >= deadline {
                return Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "timed out waiting for the verifier process slot",
                ));
            }
            let claim = match PROCESS_SUPERVISOR.try_lock() {
                Ok(state) => claim_process_slot(state),
                Err(TryLockError::Poisoned(error)) => claim_process_slot(error.into_inner()),
                Err(TryLockError::WouldBlock) => SlotClaim::Occupied,
            };
            match claim {
                SlotClaim::Acquired => return Ok(Self { released: false }),
                SlotClaim::Tainted(reason) => {
                    return Err(io::Error::other(format!(
                        "verifier process supervisor is tainted: {reason}"
                    )))
                }
                SlotClaim::Occupied => {}
            }
            thread::sleep(
                PROCESS_SLOT_POLL_INTERVAL.min(deadline.saturating_duration_since(Instant::now())),
            );
        }
    }

    fn release(&mut self) {
        if self.released {
            return;
        }
        let mut state = supervisor_state();
        state.occupied = false;
        self.released = true;
    }

    fn taint(&mut self, reason: &io::Error) {
        if self.released {
            return;
        }
        let mut state = supervisor_state();
        state.tainted = Some(reason.to_string());
        state.occupied = false;
        self.released = true;
    }
}

impl Drop for ProcessSlot {
    fn drop(&mut self) {
        self.release();
    }
}

fn supervisor_state() -> MutexGuard<'static, ProcessSupervisorState> {
    PROCESS_SUPERVISOR
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn claim_process_slot(mut state: MutexGuard<'_, ProcessSupervisorState>) -> SlotClaim {
    if let Some(reason) = &state.tainted {
        SlotClaim::Tainted(reason.clone())
    } else if state.occupied {
        SlotClaim::Occupied
    } else {
        state.occupied = true;
        SlotClaim::Acquired
    }
}

#[derive(Clone, Debug)]
struct StoredError {
    kind: io::ErrorKind,
    message: String,
}

impl StoredError {
    fn capture(error: &io::Error) -> Self {
        Self {
            kind: error.kind(),
            message: error.to_string(),
        }
    }

    fn to_io_error(&self) -> io::Error {
        io::Error::new(self.kind, self.message.clone())
    }
}

struct CaptureFiles {
    stdout: std::fs::File,
    stderr: std::fs::File,
}

impl CaptureFiles {
    fn prepare(command: &mut Command, stdin: Option<&[u8]>) -> io::Result<Self> {
        let stdout = tempfile::tempfile()?;
        let stderr = tempfile::tempfile()?;
        command.stdout(Stdio::from(stdout.try_clone()?));
        command.stderr(Stdio::from(stderr.try_clone()?));
        match stdin {
            Some(bytes) => {
                let mut input = tempfile::tempfile()?;
                input.write_all(bytes)?;
                input.rewind()?;
                command.stdin(Stdio::from(input));
            }
            None => {
                command.stdin(Stdio::null());
            }
        }
        Ok(Self { stdout, stderr })
    }

    fn output(mut self, status: ExitStatus) -> io::Result<Output> {
        self.stdout.rewind()?;
        self.stderr.rewind()?;
        let mut stdout = Vec::new();
        let mut stderr = Vec::new();
        self.stdout.read_to_end(&mut stdout)?;
        self.stderr.read_to_end(&mut stderr)?;
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    }
}

pub(crate) fn run_captured_command(
    command: &mut Command,
    stdin: Option<&[u8]>,
    timeout: Duration,
) -> io::Result<Output> {
    run_captured_command_until(command, stdin, Instant::now() + timeout)
}

fn run_captured_command_until(
    command: &mut Command,
    stdin: Option<&[u8]>,
    deadline: Instant,
) -> io::Result<Output> {
    let capture = CaptureFiles::prepare(command, stdin)?;
    let mut child = spawn_isolated_process(command, deadline)?;
    let waited = child.wait_until(deadline);
    let status = match waited {
        Ok(Some(status)) => {
            child.finish()?;
            status
        }
        Ok(None) => {
            child.finish()?;
            return Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "captured verifier helper timed out",
            ));
        }
        Err(wait_error) => {
            return match child.finish() {
                Ok(()) => Err(wait_error),
                Err(cleanup_error) => Err(cleanup_error),
            };
        }
    };
    capture.output(status)
}

fn run_direct_captured_command_until(
    command: &mut Command,
    deadline: Instant,
) -> io::Result<Output> {
    if Instant::now() >= deadline {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "captured verifier helper deadline elapsed before spawn",
        ));
    }
    let capture = CaptureFiles::prepare(command, None)?;
    let mut child = command.spawn()?;
    match child.wait_timeout(deadline.saturating_duration_since(Instant::now())) {
        Ok(Some(status)) => capture.output(status),
        Ok(None) => {
            let _ = child.kill();
            reap_in_background(child);
            Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "captured verifier helper timed out",
            ))
        }
        Err(error) => {
            let _ = child.kill();
            reap_in_background(child);
            Err(error)
        }
    }
}

fn reap_in_background(mut child: Child) {
    thread::spawn(move || {
        let _ = child.wait();
    });
}

#[cfg(test)]
#[derive(Clone)]
struct CleanupGate {
    entered: std::sync::Arc<std::sync::Barrier>,
    release: std::sync::Arc<std::sync::Barrier>,
}

pub(crate) struct IsolatedChild {
    child: Child,
    slot: ProcessSlot,
    finished: bool,
    final_error: Option<StoredError>,
    #[cfg(unix)]
    containment: unix::Containment,
    #[cfg(test)]
    cleanup_gate: Option<CleanupGate>,
    #[cfg(test)]
    inject_cleanup_failure: bool,
}

impl IsolatedChild {
    pub(crate) fn wait_until(&mut self, deadline: Instant) -> io::Result<Option<ExitStatus>> {
        loop {
            #[cfg(unix)]
            if unix::pending_signal().is_some() {
                return match self.finish() {
                    Err(error) => Err(error),
                    Ok(()) => Err(io::Error::new(
                        io::ErrorKind::Interrupted,
                        "verifier interrupted after child cleanup",
                    )),
                };
            }

            let now = Instant::now();
            if now >= deadline {
                return Ok(None);
            }
            let wait = PROCESS_WAIT_POLL_INTERVAL.min(deadline.saturating_duration_since(now));
            if let Some(status) = self.child.wait_timeout(wait)? {
                #[cfg(unix)]
                if unix::pending_signal().is_some() {
                    return match self.finish() {
                        Err(error) => Err(error),
                        Ok(()) => Err(io::Error::new(
                            io::ErrorKind::Interrupted,
                            "verifier interrupted after child cleanup",
                        )),
                    };
                }
                return Ok(Some(status));
            }
        }
    }

    pub(crate) fn finish(&mut self) -> io::Result<()> {
        if self.finished {
            return self
                .final_error
                .as_ref()
                .map_or(Ok(()), |error| Err(error.to_io_error()));
        }

        let deadline = Instant::now() + PROCESS_CLEANUP_TIMEOUT;
        let mut failure = None;

        #[cfg(unix)]
        if let Err(error) = self.containment.freeze_and_terminate(deadline) {
            failure = Some(error);
        }

        let _ = self.child.kill();
        match self
            .child
            .wait_timeout(deadline.saturating_duration_since(Instant::now()))
        {
            Ok(Some(_)) => {}
            Ok(None) => {
                failure.get_or_insert_with(|| {
                    io::Error::new(io::ErrorKind::TimedOut, "isolated child did not terminate")
                });
            }
            Err(error) => {
                failure.get_or_insert(error);
            }
        }

        #[cfg(test)]
        if let Some(gate) = &self.cleanup_gate {
            gate.entered.wait();
            gate.release.wait();
        }

        #[cfg(unix)]
        if let Err(error) = self.containment.prove_gone(deadline) {
            failure.get_or_insert(error);
        }

        #[cfg(test)]
        if self.inject_cleanup_failure {
            failure.get_or_insert_with(|| io::Error::other("injected cleanup proof failure"));
        }

        #[cfg(unix)]
        let mut interrupted = None;
        #[cfg(unix)]
        if failure.is_none() {
            match self.containment.complete_registration() {
                Ok(signal) => interrupted = signal,
                Err(error) => failure = Some(error),
            }
        }

        if let Some(error) = failure {
            self.slot.taint(&error);
            self.final_error = Some(StoredError::capture(&error));
        } else {
            self.slot.release();
            #[cfg(unix)]
            if let Some(signal) = interrupted {
                let error = unix_interrupted_error(signal);
                self.final_error = Some(StoredError::capture(&error));
            }
        }
        self.finished = true;

        self.final_error
            .as_ref()
            .map_or(Ok(()), |error| Err(error.to_io_error()))
    }

    #[cfg(test)]
    pub(crate) fn set_cleanup_gate(
        &mut self,
        entered: std::sync::Arc<std::sync::Barrier>,
        release: std::sync::Arc<std::sync::Barrier>,
    ) {
        self.cleanup_gate = Some(CleanupGate { entered, release });
    }

    #[cfg(test)]
    pub(crate) fn inject_cleanup_failure(&mut self) {
        self.inject_cleanup_failure = true;
    }

    #[cfg(all(test, unix))]
    pub(crate) fn set_snapshot_command_factory(&mut self, factory: fn() -> Command) {
        self.containment.set_snapshot_command_factory(factory);
    }
}

#[cfg(unix)]
fn unix_interrupted_error(signal: i32) -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        format!("verifier received termination signal {signal}; child tree was cleaned"),
    )
}

impl Deref for IsolatedChild {
    type Target = Child;

    fn deref(&self) -> &Self::Target {
        &self.child
    }
}

impl DerefMut for IsolatedChild {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.child
    }
}

impl Drop for IsolatedChild {
    fn drop(&mut self) {
        let _ = self.finish();
    }
}

pub(crate) fn spawn_isolated_process(
    command: &mut Command,
    deadline: Instant,
) -> io::Result<IsolatedChild> {
    require_descendant_containment()?;
    let slot = ProcessSlot::acquire(deadline)?;
    #[cfg(unix)]
    let marker = unix::prepare(command)?;
    if Instant::now() >= deadline {
        #[cfg(unix)]
        if let Some(signal) = unix::spawn_failed()? {
            return Err(unix_interrupted_error(signal));
        }
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "verifier process deadline elapsed before spawn",
        ));
    }
    let child = match command.spawn() {
        Ok(child) => child,
        Err(error) => {
            #[cfg(unix)]
            if let Some(signal) = unix::spawn_failed()? {
                return Err(unix_interrupted_error(signal));
            }
            return Err(error);
        }
    };
    #[cfg(unix)]
    let containment = unix::register(&child, marker);
    Ok(IsolatedChild {
        child,
        slot,
        finished: false,
        final_error: None,
        #[cfg(unix)]
        containment,
        #[cfg(test)]
        cleanup_gate: None,
        #[cfg(test)]
        inject_cleanup_failure: false,
    })
}

#[cfg(unix)]
fn require_descendant_containment() -> io::Result<()> {
    Ok(())
}

#[cfg(not(unix))]
fn require_descendant_containment() -> io::Result<()> {
    Err(io::Error::new(
        io::ErrorKind::Unsupported,
        "verifier subprocesses require proven descendant containment on this host",
    ))
}

#[cfg(all(test, not(unix)))]
mod non_unix_tests {
    use super::*;

    #[test]
    fn subprocess_execution_fails_closed_without_descendant_containment() {
        let mut command = Command::new("command-that-must-not-start");
        let error = spawn_isolated_process(&mut command, Instant::now() + Duration::from_secs(1))
            .err()
            .expect("non-Unix execution must fail before spawning");

        assert_eq!(error.kind(), io::ErrorKind::Unsupported);
        assert!(error.to_string().contains("descendant containment"));
    }
}
