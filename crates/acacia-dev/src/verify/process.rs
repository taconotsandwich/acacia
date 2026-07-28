use std::{
    io::{self, Read, Seek, Write},
    ops::{Deref, DerefMut},
    process::{Child, Command, ExitStatus, Output, Stdio},
    sync::{Condvar, Mutex, MutexGuard},
    thread,
    time::{Duration, Instant},
};

use wait_timeout::ChildExt;

#[cfg(unix)]
#[path = "process_unix.rs"]
mod unix;

const PROCESS_WAIT_POLL_INTERVAL: Duration = Duration::from_millis(20);
const PROCESS_CLEANUP_TIMEOUT: Duration = Duration::from_secs(2);
pub(crate) const VERIFIER_HELPER_TIMEOUT: Duration = Duration::from_secs(120);

#[derive(Default)]
struct ProcessSupervisorState {
    occupied: bool,
    tainted: Option<String>,
    next_ticket: u64,
    serving_ticket: u64,
}

struct ProcessSupervisor {
    state: Mutex<ProcessSupervisorState>,
    available: Condvar,
}

impl ProcessSupervisor {
    const fn new() -> Self {
        Self {
            state: Mutex::new(ProcessSupervisorState {
                occupied: false,
                tainted: None,
                next_ticket: 0,
                serving_ticket: 0,
            }),
            available: Condvar::new(),
        }
    }

    fn state(&self) -> MutexGuard<'_, ProcessSupervisorState> {
        self.state
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    fn acquire(&self) -> io::Result<ProcessSlot<'_>> {
        let queued_at = Instant::now();
        let mut state = self.state();
        if let Some(reason) = &state.tainted {
            return Err(supervisor_tainted_error(reason));
        }
        let ticket = state.next_ticket;
        state.next_ticket = state
            .next_ticket
            .checked_add(1)
            .ok_or_else(|| io::Error::other("verifier process supervisor ticket exhausted"))?;

        loop {
            if let Some(reason) = &state.tainted {
                return Err(supervisor_tainted_error(reason));
            }
            if !state.occupied && state.serving_ticket == ticket {
                let next_serving_ticket = state.serving_ticket.checked_add(1).ok_or_else(|| {
                    io::Error::other("verifier process supervisor serving ticket exhausted")
                })?;
                state.occupied = true;
                state.serving_ticket = next_serving_ticket;
                let queued_for = queued_at.elapsed();
                drop(state);
                return Ok(ProcessSlot {
                    supervisor: self,
                    queued_for,
                    released: false,
                });
            }
            state = self
                .available
                .wait(state)
                .unwrap_or_else(std::sync::PoisonError::into_inner);
        }
    }

    #[cfg(test)]
    fn queued_waiters(&self) -> u64 {
        let state = self.state();
        state.next_ticket - state.serving_ticket
    }
}

static PROCESS_SUPERVISOR: ProcessSupervisor = ProcessSupervisor::new();

struct ProcessSlot<'a> {
    supervisor: &'a ProcessSupervisor,
    queued_for: Duration,
    released: bool,
}

fn supervisor_tainted_error(reason: &str) -> io::Error {
    io::Error::other(format!("verifier process supervisor is tainted: {reason}"))
}

impl ProcessSlot<'_> {
    fn execution_deadline(&self, prequeue_deadline: Instant) -> io::Result<Instant> {
        prequeue_deadline
            .checked_add(self.queued_for)
            .ok_or_else(|| io::Error::other("verifier process execution deadline overflow"))
    }

    fn release(&mut self) {
        if self.released {
            return;
        }
        let mut state = self.supervisor.state();
        state.occupied = false;
        self.released = true;
        drop(state);
        self.supervisor.available.notify_all();
    }

    fn taint(&mut self, reason: &io::Error) {
        if self.released {
            return;
        }
        let mut state = self.supervisor.state();
        state.tainted = Some(reason.to_string());
        state.occupied = false;
        self.released = true;
        drop(state);
        self.supervisor.available.notify_all();
    }
}

impl Drop for ProcessSlot<'_> {
    fn drop(&mut self) {
        self.release();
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
    slot: ProcessSlot<'static>,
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
        let deadline = self.slot.execution_deadline(deadline)?;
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
    if Instant::now() >= deadline {
        return Err(io::Error::new(
            io::ErrorKind::TimedOut,
            "verifier process deadline elapsed before spawn",
        ));
    }
    let slot = PROCESS_SUPERVISOR.acquire()?;
    let execution_deadline = slot.execution_deadline(deadline)?;
    #[cfg(unix)]
    let marker = unix::prepare(command)?;
    if Instant::now() >= execution_deadline {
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

#[cfg(test)]
mod supervisor_tests {
    use std::sync::{mpsc, Arc};

    use super::*;

    fn wait_for_queued_waiters(supervisor: &ProcessSupervisor, expected: u64) {
        let deadline = Instant::now() + Duration::from_secs(5);
        while supervisor.queued_waiters() != expected {
            assert!(
                Instant::now() < deadline,
                "process supervisor did not enqueue {expected} waiter(s)"
            );
            thread::yield_now();
        }
    }

    #[test]
    fn process_supervisor_serves_waiters_fifo_without_barging_or_starvation() {
        let supervisor = Arc::new(ProcessSupervisor::new());
        let holder = supervisor.acquire().unwrap();
        let (acquired_tx, acquired_rx) = mpsc::channel();
        let mut waiters = Vec::new();

        for expected in 0..6 {
            let waiter_supervisor = Arc::clone(&supervisor);
            let acquired_tx = acquired_tx.clone();
            waiters.push(thread::spawn(move || {
                let _slot = waiter_supervisor.acquire().unwrap();
                acquired_tx.send(expected).unwrap();
            }));
            wait_for_queued_waiters(&supervisor, expected + 1);
        }
        drop(acquired_tx);
        drop(holder);

        for expected in 0..6 {
            assert_eq!(
                acquired_rx.recv_timeout(Duration::from_secs(5)).unwrap(),
                expected
            );
        }
        for waiter in waiters {
            waiter.join().unwrap();
        }
    }

    #[test]
    fn process_supervisor_taint_wakes_every_queued_waiter() {
        let supervisor = Arc::new(ProcessSupervisor::new());
        let mut holder = supervisor.acquire().unwrap();
        let (result_tx, result_rx) = mpsc::channel();
        let mut waiters = Vec::new();

        for expected in 0..3 {
            let waiter_supervisor = Arc::clone(&supervisor);
            let result_tx = result_tx.clone();
            waiters.push(thread::spawn(move || {
                let result = waiter_supervisor
                    .acquire()
                    .map(|_| ())
                    .map_err(|error| error.to_string());
                result_tx.send(result).unwrap();
            }));
            wait_for_queued_waiters(&supervisor, expected + 1);
        }
        drop(result_tx);
        holder.taint(&io::Error::other("test cleanup proof failed"));

        for _ in 0..3 {
            let error = result_rx
                .recv_timeout(Duration::from_secs(5))
                .unwrap()
                .unwrap_err();
            assert!(error.contains("tainted"), "{error}");
            assert!(error.contains("test cleanup proof failed"), "{error}");
        }
        for waiter in waiters {
            waiter.join().unwrap();
        }
    }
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
