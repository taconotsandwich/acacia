use std::ffi::OsString;
use std::fmt;
use std::io::{Read, Write};
#[cfg(unix)]
use std::net::Shutdown;
use std::net::TcpStream;
#[cfg(unix)]
use std::os::unix::net::UnixStream;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::{Duration, Instant};

use crate::{ProcessContainment, ProcessSpawnError};

mod stderr;
pub use stderr::{MAX_STDERR_LINE_BYTES, MAX_STDERR_LINES, StderrLines};
mod transport;
use stderr::StderrReader;
use transport::Transport;
mod tcp;
use tcp::InterruptibleTcp;

#[cfg(test)]
#[path = "tests/line_channel.rs"]
mod tests;

const EXIT_GRACE: Duration = Duration::from_secs(2);
const EXIT_POLL: Duration = Duration::from_millis(5);
const CANCEL_POLL: Duration = Duration::from_millis(10);
pub const MAX_LINE_FRAME_BYTES: usize = 16 * 1024 * 1024;

/// A single failure encountered while tearing down a [`LineChannel`] and its contained child process.
#[derive(Clone, Debug, thiserror::Error)]
pub enum LineChannelCleanupError {
    #[error("shut down process socket: {source}")]
    SocketShutdown {
        #[source]
        source: Arc<std::io::Error>,
    },
    #[error("read child exit status: {source}")]
    ReadChildExitStatus {
        #[source]
        source: Arc<std::io::Error>,
    },
    #[error("terminate process containment: {source}")]
    TerminateContainment {
        #[source]
        source: Arc<std::io::Error>,
    },
    #[error("kill process: {source}")]
    KillChild {
        #[source]
        source: Arc<std::io::Error>,
    },
    #[error("process did not exit after termination")]
    ChildExitTimeout,
    #[error("reap process: {source}")]
    ReapChild {
        #[source]
        source: Arc<std::io::Error>,
    },
    #[error("spawned child could not be reaped after termination")]
    SpawnedChildReapTimeout,
    #[error("process containment remained populated after termination")]
    ContainmentRemainedPopulated,
    #[error("verify process containment: {source}")]
    VerifyContainment {
        #[source]
        source: Arc<std::io::Error>,
    },
    #[error("process transport worker remained blocked after cleanup")]
    TransportWorkerBlocked,
    #[error("process transport worker panicked")]
    TransportWorkerPanicked,
    #[error("reader of the process's standard error remained blocked after cleanup")]
    StderrReaderBlocked,
    #[error("reader of the process's standard error panicked")]
    StderrReaderPanicked,
}

fn write_cleanup_errors(formatter: &mut fmt::Formatter<'_>, errors: &[LineChannelCleanupError]) -> fmt::Result {
    for (index, error) in errors.iter().enumerate() {
        if index > 0 {
            formatter.write_str("; ")?;
        }
        write!(formatter, "{error}")?;
    }
    Ok(())
}

/// Cleanup status recorded alongside a [`LineChannelError`] that retired the channel.
#[derive(Clone, Debug)]
pub enum LineChannelCleanup {
    Exited(ExitStatus),
    None,
    Incomplete(Vec<LineChannelCleanupError>),
}

impl LineChannelCleanup {
    fn first_error(&self) -> Option<&LineChannelCleanupError> {
        match self {
            Self::Incomplete(errors) => errors.first(),
            Self::Exited(_) | Self::None => None,
        }
    }

    fn write_suffix(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Exited(status) => write!(formatter, "; {}", exit_description(*status)),
            Self::None => Ok(()),
            Self::Incomplete(errors) => {
                formatter.write_str("; cleanup failed: ")?;
                write_cleanup_errors(formatter, errors)
            }
        }
    }
}

/// Why spawning, communicating over, or closing a [`LineChannel`] failed.
#[derive(Clone, Debug)]
pub enum LineChannelError {
    SocketPair {
        source: Arc<std::io::Error>,
    },
    Spawn {
        program: OsString,
        source: Arc<ProcessSpawnError>,
    },
    CloneSocketAfterSpawn {
        source: Arc<std::io::Error>,
        cleanup: Result<(), LineChannelCleanupError>,
    },
    MissingPipes {
        cleanup: Result<(), LineChannelCleanupError>,
    },
    ConfigureSocket {
        source: Arc<std::io::Error>,
    },
    CloneResponseSocket {
        source: Arc<std::io::Error>,
    },
    CloneRequestSocket {
        source: Arc<std::io::Error>,
    },
    TimeoutOverflow,
    Canceled {
        cleanup: LineChannelCleanup,
    },
    DeadlineExceeded {
        cleanup: LineChannelCleanup,
    },
    TimedOut {
        timeout: Duration,
        cleanup: LineChannelCleanup,
    },
    SendOneway {
        source: Arc<std::io::Error>,
        cleanup: LineChannelCleanup,
    },
    SendRequest {
        source: Arc<std::io::Error>,
        cleanup: LineChannelCleanup,
    },
    Exchange {
        source: Arc<std::io::Error>,
        cleanup: LineChannelCleanup,
    },
    ClosedWithoutAnswering {
        cleanup: LineChannelCleanup,
    },
    ExitedBeforeAnswering {
        cleanup: LineChannelCleanup,
    },
    StatusQuery {
        source: Arc<std::io::Error>,
        cleanup: LineChannelCleanup,
    },
    TransportStopped {
        cleanup: LineChannelCleanup,
    },
    CleanupIncomplete {
        errors: Vec<LineChannelCleanupError>,
    },
    ShutDown,
    Aborted,
    Retired {
        reason: String,
    },
}

impl fmt::Display for LineChannelError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SocketPair { source } => write!(formatter, "process channel socket: {source}"),
            Self::Spawn { program, source } => write!(formatter, "process {program:?} could not be started: {source}"),
            Self::CloneSocketAfterSpawn { source, cleanup } => match cleanup {
                Ok(()) => write!(formatter, "process channel socket: {source}; cleanup completed"),
                Err(error) => write!(formatter, "process channel socket: {source}; cleanup failed: {error}"),
            },
            Self::MissingPipes { cleanup } => match cleanup {
                Ok(()) => formatter.write_str("process started without both pipes; cleanup completed"),
                Err(error) => write!(formatter, "process started without both pipes; cleanup failed: {error}"),
            },
            Self::ConfigureSocket { source } => write!(formatter, "configure process socket: {source}"),
            Self::CloneResponseSocket { source } => write!(formatter, "clone response socket: {source}"),
            Self::CloneRequestSocket { source } => write!(formatter, "clone request socket: {source}"),
            Self::TimeoutOverflow => formatter.write_str("process request timeout cannot be represented"),
            Self::Canceled { cleanup } => {
                formatter.write_str("the process request was canceled")?;
                cleanup.write_suffix(formatter)
            }
            Self::DeadlineExceeded { cleanup } => {
                formatter.write_str("the process exceeded its deadline")?;
                cleanup.write_suffix(formatter)
            }
            Self::TimedOut { timeout, cleanup } => {
                write!(
                    formatter,
                    "the process did not answer within {} ms",
                    timeout.as_millis()
                )?;
                cleanup.write_suffix(formatter)
            }
            Self::SendOneway { source, cleanup } => {
                write!(formatter, "sending a one-way message to the child failed: {source}")?;
                cleanup.write_suffix(formatter)
            }
            Self::SendRequest { source, cleanup } => {
                write!(formatter, "sending a process request to the child failed: {source}")?;
                cleanup.write_suffix(formatter)
            }
            Self::Exchange { source, cleanup } => {
                write!(
                    formatter,
                    "exchanging a process request with the child failed: {source}"
                )?;
                cleanup.write_suffix(formatter)
            }
            Self::ClosedWithoutAnswering { cleanup } => {
                formatter.write_str("the process closed its answer stream without answering")?;
                cleanup.write_suffix(formatter)
            }
            Self::ExitedBeforeAnswering { cleanup } => {
                formatter.write_str("the process exited before answering")?;
                cleanup.write_suffix(formatter)
            }
            Self::StatusQuery { source, cleanup } => {
                write!(formatter, "querying the process's status failed: {source}")?;
                cleanup.write_suffix(formatter)
            }
            Self::TransportStopped { cleanup } => {
                formatter.write_str("the process transport stopped without answering")?;
                cleanup.write_suffix(formatter)
            }
            Self::CleanupIncomplete { errors } => write_cleanup_errors(formatter, errors),
            Self::ShutDown => formatter.write_str("the process channel was shut down"),
            Self::Aborted => formatter.write_str("the process was aborted"),
            Self::Retired { reason } => formatter.write_str(reason),
        }
    }
}

impl std::error::Error for LineChannelError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SocketPair { source }
            | Self::CloneSocketAfterSpawn { source, .. }
            | Self::ConfigureSocket { source }
            | Self::CloneResponseSocket { source }
            | Self::CloneRequestSocket { source }
            | Self::SendOneway { source, .. }
            | Self::SendRequest { source, .. }
            | Self::Exchange { source, .. }
            | Self::StatusQuery { source, .. } => Some(source.as_ref()),
            Self::Spawn { source, .. } => Some(source.as_ref()),
            Self::MissingPipes { cleanup } => cleanup.as_ref().err().map(|e| e as &(dyn std::error::Error + 'static)),
            Self::Canceled { cleanup }
            | Self::DeadlineExceeded { cleanup }
            | Self::TimedOut { cleanup, .. }
            | Self::ClosedWithoutAnswering { cleanup }
            | Self::ExitedBeforeAnswering { cleanup }
            | Self::TransportStopped { cleanup } => {
                cleanup.first_error().map(|e| e as &(dyn std::error::Error + 'static))
            }
            Self::CleanupIncomplete { errors } => errors.first().map(|e| e as &(dyn std::error::Error + 'static)),
            Self::TimeoutOverflow | Self::ShutDown | Self::Aborted | Self::Retired { .. } => None,
        }
    }
}

pub struct LineChannel {
    transport: Transport,
    child: Option<Child>,
    containment: Option<ProcessContainment>,
    socket: Option<Socket>,
    stderr: Option<StderrReader>,
    timeout: Duration,
    deadline: Option<Instant>,
    cancellation: Option<Arc<AtomicBool>>,
    failure: Option<LineChannelError>,
    cleanup: Option<Result<Option<ExitStatus>, Vec<LineChannelCleanupError>>>,
}

impl LineChannel {
    /// Start `command` and speak to it over its standard input and output.
    ///
    /// On Unix both are one end of a socket pair, which belongs to this
    /// channel and the child alone: it has no path and no listener, and the
    /// child reads end of input as soon as this side closes or exits.
    #[cfg(unix)]
    pub fn spawn(command: &mut Command, timeout: Duration) -> Result<Self, LineChannelError> {
        crate::trace_env::propagate_trace_env(command);
        let socket_err = |error: std::io::Error| LineChannelError::SocketPair {
            source: Arc::new(error),
        };
        let (ours, theirs) = UnixStream::pair().map_err(socket_err)?;
        let theirs_out = theirs.try_clone().map_err(socket_err)?;
        command
            .stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs)))
            .stdout(Stdio::from(std::os::fd::OwnedFd::from(theirs_out)));
        let spawned = ProcessContainment::spawn(command);
        // The command keeps the child's ends until they are replaced, and this
        // side must hold none of them, or it never reads the child's close.
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let (mut process, containment) = spawned.map_err(|error| LineChannelError::Spawn {
            program: command.get_program().to_os_string(),
            source: Arc::new(error),
        })?;
        let ends = ours
            .try_clone()
            .and_then(|answers| ours.try_clone().map(|requests| (answers, requests)));
        let (answers, requests) = match ends {
            Ok(ends) => ends,
            Err(error) => {
                let cleanup = abort_spawn(&mut process, &containment);
                return Err(LineChannelError::CloneSocketAfterSpawn {
                    source: Arc::new(error),
                    cleanup,
                });
            }
        };
        let mut channel = Self::new(
            Box::new(answers),
            Box::new(requests),
            Some(process),
            Some(containment),
            timeout,
        );
        channel.socket = Some(Socket::Unix(ours));
        Ok(channel)
    }

    /// Start `command` and speak to it over its standard input and output.
    #[cfg(not(unix))]
    pub fn spawn(command: &mut Command, timeout: Duration) -> Result<Self, LineChannelError> {
        crate::trace_env::propagate_trace_env(command);
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let (mut process, containment) =
            ProcessContainment::spawn(command).map_err(|error| LineChannelError::Spawn {
                program: command.get_program().to_os_string(),
                source: Arc::new(error),
            })?;
        let (Some(answers), Some(requests)) = (process.stdout.take(), process.stdin.take()) else {
            let cleanup = abort_spawn(&mut process, &containment);
            return Err(LineChannelError::MissingPipes { cleanup });
        };
        Ok(Self::new(
            Box::new(answers),
            Box::new(requests),
            Some(process),
            Some(containment),
            timeout,
        ))
    }

    /// Start `command` as [`spawn`](Self::spawn) does, and read its standard
    /// error too. Each line goes on to this process's own standard error and
    /// waits for [`take_stderr_lines`](Self::take_stderr_lines).
    #[cfg(unix)]
    pub fn spawn_reading_stderr(command: &mut Command, timeout: Duration) -> Result<Self, LineChannelError> {
        let socket_err = |error: std::io::Error| LineChannelError::SocketPair {
            source: Arc::new(error),
        };
        let (ours, theirs) = UnixStream::pair().map_err(socket_err)?;
        let childs = theirs.try_clone().map_err(socket_err)?;
        command.stderr(Stdio::from(std::os::fd::OwnedFd::from(childs)));
        let spawned = Self::spawn(command, timeout);
        command.stderr(Stdio::inherit());
        let mut channel = spawned?;
        channel.stderr = Some(StderrReader::start(ours, theirs));
        Ok(channel)
    }

    /// Start `command` as [`spawn`](Self::spawn) does, and read its standard
    /// error too. Each line goes on to this process's own standard error and
    /// waits for [`take_stderr_lines`](Self::take_stderr_lines).
    #[cfg(not(unix))]
    pub fn spawn_reading_stderr(command: &mut Command, timeout: Duration) -> Result<Self, LineChannelError> {
        command.stderr(Stdio::piped());
        let mut channel = Self::spawn(command, timeout)?;
        channel.stderr = channel
            .child
            .as_mut()
            .and_then(|child| child.stderr.take())
            .map(StderrReader::start);
        Ok(channel)
    }

    pub fn over_transport(
        answers: impl Read + Send + 'static,
        requests: impl Write + Send + 'static,
        timeout: Duration,
    ) -> Self {
        Self::new(Box::new(answers), Box::new(requests), None, None, timeout)
    }

    pub fn over_socket(socket: TcpStream, timeout: Duration) -> Result<Self, LineChannelError> {
        let socket = InterruptibleTcp::new(socket).map_err(|error| LineChannelError::ConfigureSocket {
            source: Arc::new(error),
        })?;
        let answers = socket
            .try_clone()
            .map_err(|error| LineChannelError::CloneResponseSocket {
                source: Arc::new(error),
            })?;
        let requests = socket
            .try_clone()
            .map_err(|error| LineChannelError::CloneRequestSocket {
                source: Arc::new(error),
            })?;
        let mut channel = Self::over_transport(answers, requests, timeout);
        channel.socket = Some(Socket::Tcp(socket));
        Ok(channel)
    }

    fn new(
        answers: Box<dyn Read + Send>,
        requests: Box<dyn Write + Send>,
        child: Option<Child>,
        containment: Option<ProcessContainment>,
        timeout: Duration,
    ) -> Self {
        Self {
            transport: Transport::new(answers, requests),
            child,
            containment,
            socket: None,
            stderr: None,
            timeout,
            deadline: None,
            cancellation: None,
            failure: None,
            cleanup: None,
        }
    }

    pub fn set_cancellation(&mut self, canceled: Arc<AtomicBool>) {
        self.cancellation = Some(canceled);
    }

    pub fn set_deadline(&mut self, deadline: Instant) {
        self.deadline = Some(deadline);
    }

    pub fn child_id(&self) -> Option<u32> {
        self.child.as_ref().map(Child::id)
    }

    /// The lines the child wrote to its standard error since the last call,
    /// which are none for a child whose standard error this channel does not
    /// read. Once the channel [ended](Self::has_ended), the child's last
    /// lines are among them.
    pub fn take_stderr_lines(&mut self) -> StderrLines {
        self.stderr.as_ref().map(StderrReader::take).unwrap_or_default()
    }

    /// Whether a request can still be sent. Once the channel keeps a failure,
    /// every call answers with that.
    pub fn takes_requests(&self) -> bool {
        self.failure.is_none()
    }

    /// Whether the channel is over and its child with it.
    pub fn has_ended(&self) -> bool {
        self.cleanup.is_some()
    }

    pub fn close(&mut self, shutdown: Option<String>) -> Result<Option<ExitStatus>, LineChannelError> {
        if let Some(cleanup) = &self.cleanup {
            return cleanup
                .clone()
                .map_err(|errors| LineChannelError::CleanupIncomplete { errors });
        }
        if self.failure.is_none() {
            if let Some(frame) = shutdown {
                let _ = self.exchange(frame);
            }
            self.remember_error(LineChannelError::ShutDown);
        }
        self.cleanup(true)
            .map_err(|errors| LineChannelError::CleanupIncomplete { errors })
    }

    pub fn abort(&mut self) -> Result<(), LineChannelError> {
        self.remember_error(LineChannelError::Aborted);
        self.cleanup(false)
            .map(|_| ())
            .map_err(|errors| LineChannelError::CleanupIncomplete { errors })
    }

    pub fn remember(&mut self, reason: String) {
        self.remember_error(LineChannelError::Retired { reason });
    }

    fn remember_error(&mut self, error: LineChannelError) {
        if self.failure.is_none() {
            self.failure = Some(error);
        }
    }

    // A frame the far end never answers. It returns once the frame is queued;
    // the worker writes it behind every frame queued before it.
    pub fn send_oneway(&mut self, frame: String) -> Result<(), LineChannelError> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        self.transport.send(frame, false).map_err(|error| {
            self.retire_with(true, |cleanup| LineChannelError::SendOneway {
                source: Arc::new(error),
                cleanup,
            })
        })
    }

    pub fn exchange(&mut self, frame: String) -> Result<(String, bool), LineChannelError> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        let request_deadline = Instant::now()
            .checked_add(self.timeout)
            .ok_or(LineChannelError::TimeoutOverflow)?;
        let deadline = self
            .deadline
            .map_or(request_deadline, |limit| limit.min(request_deadline));
        if let Some(kind) = self.interrupted(deadline) {
            return Err(self.retire_interrupted(kind));
        }
        if let Err(error) = self.transport.send(frame, true) {
            return Err(self.retire_with(true, |cleanup| LineChannelError::SendRequest {
                source: Arc::new(error),
                cleanup,
            }));
        }
        loop {
            if let Some(kind) = self.interrupted(deadline) {
                return Err(self.retire_interrupted(kind));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let wait = if self.cancellation.is_some() || self.child.is_some() {
                remaining.min(CANCEL_POLL)
            } else {
                remaining
            };
            match self.transport.receive(wait) {
                Ok(Ok(frame)) => {
                    if let Some(kind) = self.interrupted(deadline) {
                        return Err(self.retire_interrupted(kind));
                    }
                    if frame.0.is_empty() {
                        return Err(
                            self.retire_with(true, |cleanup| LineChannelError::ClosedWithoutAnswering { cleanup })
                        );
                    }
                    return Ok(frame);
                }
                Ok(Err(error)) => {
                    return Err(self.retire_with(true, |cleanup| LineChannelError::Exchange {
                        source: Arc::new(error),
                        cleanup,
                    }));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(child) = &mut self.child {
                        match child.try_wait() {
                            Ok(Some(_)) => {
                                let failure = self
                                    .retire_with(true, |cleanup| LineChannelError::ExitedBeforeAnswering { cleanup });
                                // Cleanup ends the reader, which first passes on
                                // what the child wrote just before it exited.
                                if let Ok(Ok(frame)) = self.transport.receive(Duration::ZERO)
                                    && !frame.0.is_empty()
                                {
                                    return Ok(frame);
                                }
                                return Err(failure);
                            }
                            Ok(None) => {}
                            Err(error) => {
                                return Err(self.retire_with(false, |cleanup| LineChannelError::StatusQuery {
                                    source: Arc::new(error),
                                    cleanup,
                                }));
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(self.retire_with(true, |cleanup| LineChannelError::TransportStopped { cleanup }));
                }
            }
        }
    }

    fn interrupted(&self, deadline: Instant) -> Option<InterruptKind> {
        if self
            .cancellation
            .as_ref()
            .is_some_and(|canceled| canceled.load(Ordering::Acquire))
        {
            return Some(InterruptKind::Canceled);
        }
        if Instant::now() >= deadline {
            return Some(if self.deadline.is_some_and(|limit| limit <= deadline) {
                InterruptKind::DeadlineExceeded
            } else {
                InterruptKind::TimedOut(self.timeout)
            });
        }
        None
    }

    fn retire_interrupted(&mut self, kind: InterruptKind) -> LineChannelError {
        self.retire_with(false, |cleanup| match kind {
            InterruptKind::Canceled => LineChannelError::Canceled { cleanup },
            InterruptKind::DeadlineExceeded => LineChannelError::DeadlineExceeded { cleanup },
            InterruptKind::TimedOut(timeout) => LineChannelError::TimedOut { timeout, cleanup },
        })
    }

    fn retire_with(
        &mut self,
        allow_exit: bool,
        build: impl FnOnce(LineChannelCleanup) -> LineChannelError,
    ) -> LineChannelError {
        let cleanup = match self.cleanup(allow_exit) {
            Ok(Some(status)) => LineChannelCleanup::Exited(status),
            Ok(None) => LineChannelCleanup::None,
            Err(errors) => LineChannelCleanup::Incomplete(errors),
        };
        let error = build(cleanup);
        self.remember_error(error.clone());
        error
    }

    pub fn retire(&mut self, reason: String, allow_exit: bool) -> String {
        let cleanup = self.cleanup(allow_exit);
        let message = match cleanup {
            Ok(Some(status)) => format!("{reason}; {}", exit_description(status)),
            Ok(None) => reason,
            Err(errors) => {
                let joined = errors.iter().map(ToString::to_string).collect::<Vec<_>>().join("; ");
                format!("{reason}; cleanup failed: {joined}")
            }
        };
        self.remember(message.clone());
        message
    }

    fn cleanup(&mut self, allow_exit: bool) -> Result<Option<ExitStatus>, Vec<LineChannelCleanupError>> {
        if let Some(cleanup) = &self.cleanup {
            return cleanup.clone();
        }
        self.transport.close();
        let deadline = Instant::now() + EXIT_GRACE;
        let mut errors = Vec::new();
        if let Some(socket) = self.socket.take()
            && let Err(error) = socket.shutdown()
            && error.kind() != std::io::ErrorKind::NotConnected
        {
            errors.push(LineChannelCleanupError::SocketShutdown {
                source: Arc::new(error),
            });
        }
        let mut status = None;
        if allow_exit && let Some(child) = &mut self.child {
            match wait_for_exit(child, deadline) {
                Ok(value) => status = value,
                Err(error) => errors.push(LineChannelCleanupError::ReadChildExitStatus {
                    source: Arc::new(error),
                }),
            }
        }
        if let Some(containment) = &self.containment
            && let Err(error) = containment.terminate()
        {
            errors.push(LineChannelCleanupError::TerminateContainment {
                source: Arc::new(error),
            });
        }
        if let Some(child) = &mut self.child {
            if status.is_none() {
                match child.try_wait() {
                    Ok(Some(value)) => status = Some(value),
                    Ok(None) => {
                        if let Err(error) = child.kill() {
                            errors.push(LineChannelCleanupError::KillChild {
                                source: Arc::new(error),
                            });
                        }
                    }
                    Err(error) => errors.push(LineChannelCleanupError::ReadChildExitStatus {
                        source: Arc::new(error),
                    }),
                }
            }
            if status.is_none() {
                match wait_for_exit(child, Instant::now() + EXIT_GRACE) {
                    Ok(Some(value)) => status = Some(value),
                    Ok(None) => errors.push(LineChannelCleanupError::ChildExitTimeout),
                    Err(error) => errors.push(LineChannelCleanupError::ReapChild {
                        source: Arc::new(error),
                    }),
                }
            }
        }
        let cleanup_deadline = Instant::now() + EXIT_GRACE;
        if let Some(containment) = &self.containment {
            loop {
                match containment.is_empty() {
                    Ok(true) => break,
                    Ok(false) if Instant::now() < cleanup_deadline => std::thread::sleep(EXIT_POLL),
                    Ok(false) => {
                        errors.push(LineChannelCleanupError::ContainmentRemainedPopulated);
                        break;
                    }
                    Err(error) => {
                        errors.push(LineChannelCleanupError::VerifyContainment {
                            source: Arc::new(error),
                        });
                        break;
                    }
                }
            }
        }
        if let Err(error) = self.transport.join_until(cleanup_deadline) {
            errors.push(error);
        }
        if let Some(stderr) = &mut self.stderr
            && let Err(error) = stderr.finish_until(Instant::now() + EXIT_GRACE)
        {
            errors.push(error);
        }
        let outcome = if errors.is_empty() { Ok(status) } else { Err(errors) };
        self.cleanup = Some(outcome.clone());
        outcome
    }
}

enum InterruptKind {
    Canceled,
    DeadlineExceeded,
    TimedOut(Duration),
}

/// The socket under a channel, shut down when the channel ends so a reader
/// blocked on it wakes at once.
enum Socket {
    Tcp(InterruptibleTcp),
    #[cfg(unix)]
    Unix(UnixStream),
}

impl Socket {
    fn shutdown(&self) -> std::io::Result<()> {
        match self {
            Self::Tcp(socket) => socket.shutdown(),
            #[cfg(unix)]
            Self::Unix(socket) => socket.shutdown(Shutdown::Both),
        }
    }
}

fn abort_spawn(child: &mut Child, containment: &ProcessContainment) -> Result<(), LineChannelCleanupError> {
    containment
        .terminate()
        .map_err(|error| LineChannelCleanupError::TerminateContainment {
            source: Arc::new(error),
        })?;
    match wait_for_exit(child, Instant::now() + EXIT_GRACE).map_err(|error| LineChannelCleanupError::ReapChild {
        source: Arc::new(error),
    })? {
        Some(_) => Ok(()),
        None => Err(LineChannelCleanupError::SpawnedChildReapTimeout),
    }
}

fn wait_for_exit(child: &mut Child, deadline: Instant) -> std::io::Result<Option<ExitStatus>> {
    loop {
        if let Some(status) = child.try_wait()? {
            return Ok(Some(status));
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
        std::thread::sleep(EXIT_POLL);
    }
}

fn exit_description(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("the process exited with status {code}"),
        None => format!("the process was killed by a signal ({status})"),
    }
}

impl std::fmt::Debug for LineChannel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("LineChannel")
            .field("child", &self.child_id())
            .field("failure", &self.failure)
            .finish()
    }
}

impl Drop for LineChannel {
    fn drop(&mut self) {
        if self.cleanup.is_none() {
            let _ = self.abort();
        }
    }
}
