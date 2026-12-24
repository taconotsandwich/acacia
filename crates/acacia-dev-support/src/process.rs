use std::{
    io,
    process::{Command, Output},
    time::Duration,
};
use std::{
    io::{Read, Seek, Write},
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
        Ok(Output { status, stdout, stderr })
    }
}

/// One stream of a relayed helper: a file the helper writes through a handle
/// of its own, so this process reads what is there so far at its own position.
struct RelayedStream {
    file: tempfile::NamedTempFile,
    read: Vec<u8>,
}

impl RelayedStream {
    /// The stream and the handle the helper writes it through.
    fn prepare() -> io::Result<(Self, std::fs::File)> {
        let file = tempfile::NamedTempFile::new()?;
        let writer = file.reopen()?;
        Ok((Self { file, read: Vec::new() }, writer))
    }

    /// Writes what the helper has written since the last call to `sink`.
    fn pass_on(&mut self, mut sink: impl Write) -> io::Result<()> {
        let passed = self.read.len();
        self.file.read_to_end(&mut self.read)?;
        sink.write_all(&self.read[passed..])?;
        sink.flush()
    }
}

struct RelayFiles {
    stdout: RelayedStream,
    stderr: RelayedStream,
}

impl RelayFiles {
    fn prepare(command: &mut Command) -> io::Result<Self> {
        let (stdout, stdout_writer) = RelayedStream::prepare()?;
        let (stderr, stderr_writer) = RelayedStream::prepare()?;
        command.stdin(Stdio::null());
        command.stdout(Stdio::from(stdout_writer));
        command.stderr(Stdio::from(stderr_writer));
        Ok(Self { stdout, stderr })
    }

    fn pass_on(&mut self) -> io::Result<()> {
        self.stdout.pass_on(io::stdout())?;
        self.stderr.pass_on(io::stderr())
    }

    fn output(mut self, status: ExitStatus) -> io::Result<Output> {
        self.pass_on()?;
        Ok(Output {
            status,
            stdout: self.stdout.read,
            stderr: self.stderr.read,
        })
    }
}

/// Runs a contained helper with its output captured and its
/// stdin closed. When this returns, nothing the helper started is left
/// running: its descendants are killed on every path, including a normal
/// exit that left background descendants behind.
pub fn run_captured_command(command: &mut Command, timeout: Duration) -> io::Result<Output> {
    let capture = CaptureFiles::prepare(command)?;
    let status = run_contained(command, Some(Instant::now() + timeout), || Ok(()))?;
    capture.output(status)
}

/// Runs a contained helper as [`run_captured_command`] does, and passes its
/// output on to this process's own stdout and stderr while it runs. Whoever
/// reads this process's output sees a build the helper runs as it goes on
/// instead of when the helper ends: the step runner reads cargo's and
/// MSBuild's lines there to keep build time out of a step's timeout. Without a
/// `timeout` the helper runs until it ends or a termination signal arrives.
pub fn run_relayed_command(command: &mut Command, timeout: Option<Duration>) -> io::Result<Output> {
    let mut relay = RelayFiles::prepare(command)?;
    let deadline = timeout.map(|timeout| Instant::now() + timeout);
    let status = run_contained(command, deadline, || relay.pass_on())?;
    relay.output(status)
}

/// Runs the helper under containment until it ends, `deadline` passes or a
/// termination signal arrives, calling `while_running` between its waits.
fn run_contained(
    command: &mut Command,
    deadline: Option<Instant>,
    mut while_running: impl FnMut() -> io::Result<()>,
) -> io::Result<ExitStatus> {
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
        let mut wait = PROCESS_WAIT_POLL_INTERVAL;
        if let Some(deadline) = deadline {
            let now = Instant::now();
            if now >= deadline {
                break Err(io::Error::new(
                    io::ErrorKind::TimedOut,
                    "captured verifier helper timed out",
                ));
            }
            wait = wait.min(deadline - now);
        }
        match child.wait_timeout(wait) {
            Ok(Some(status)) => break Ok(status),
            Ok(None) => {}
            Err(error) => break Err(error),
        }
        if let Err(error) = while_running() {
            break Err(error);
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
    Ok(status)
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
