use std::{
    io,
    process::{Command, Output},
    time::Duration,
};
use std::{
    io::{Read, Seek},
    process::{ExitStatus, Stdio},
    time::Instant,
};

use acacia_process_supervisor::ProcessContainment;
use wait_timeout::ChildExt;

#[cfg(unix)]
#[path = "process_unix.rs"]
mod unix;

const PROCESS_WAIT_POLL_INTERVAL: Duration = Duration::from_millis(20);
pub const VERIFIER_HELPER_TIMEOUT: Duration = Duration::from_secs(120);

struct CaptureFiles {
    stdout: std::fs::File,
    stderr: std::fs::File,
}

impl CaptureFiles {
    fn prepare(command: &mut Command) -> io::Result<Self> {
        let stdout = tempfile::tempfile()?;
        let stderr = tempfile::tempfile()?;
        command.stdin(Stdio::null());
        command.stdout(Stdio::from(stdout.try_clone()?));
        command.stderr(Stdio::from(stderr.try_clone()?));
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

/// Runs a contained helper with its output captured and its
/// stdin closed. When this returns, nothing the helper started is left
/// running: its descendants are killed on every path, including a normal
/// exit that left background descendants behind.
pub fn run_captured_command(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let deadline = Instant::now() + timeout;
    let capture = CaptureFiles::prepare(command)?;
    #[cfg(unix)]
    let _reservation = unix::prepare()?;
    let (mut child, containment) = ProcessContainment::spawn(command).map_err(|error| {
        #[cfg(unix)]
        if let Some(signal) = unix::pending_signal() {
            return unix_interrupted_error(signal);
        }
        error.into_source()
    })?;
    let outcome = loop {
        #[cfg(unix)]
        if let Some(signal) = unix::pending_signal() {
            break Err(unix_interrupted_error(signal));
        }
        let now = Instant::now();
        if now >= deadline {
            break Err(io::Error::new(
                io::ErrorKind::TimedOut,
                "captured verifier helper timed out",
            ));
        }
        match child.wait_timeout(PROCESS_WAIT_POLL_INTERVAL.min(deadline - now)) {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
    };
    let cleanup = containment.terminate();
    if outcome.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    let status = outcome?;
    cleanup?;
    #[cfg(unix)]
    if let Some(signal) = unix::pending_signal() {
        return Err(unix_interrupted_error(signal));
    }
    capture.output(status)
}

#[cfg(unix)]
fn unix_interrupted_error(signal: i32) -> io::Error {
    io::Error::new(
        io::ErrorKind::Interrupted,
        format!("verifier received termination signal {signal}; child tree was cleaned"),
    )
}

#[cfg(test)]
#[path = "tests/process/mod.rs"]
mod tests;
