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

use crate::ProcessContainment;

mod transport;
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

pub struct LineChannel {
    transport: Transport,
    child: Option<Child>,
    containment: Option<ProcessContainment>,
    socket: Option<Socket>,
    timeout: Duration,
    deadline: Option<Instant>,
    cancellation: Option<Arc<AtomicBool>>,
    failure: Option<String>,
    cleanup: Option<Result<Option<ExitStatus>, String>>,
}

impl LineChannel {
    /// Start `command` and speak to it over its standard input and output.
    ///
    /// On Unix both are one end of a socket pair, which belongs to this
    /// channel and the child alone: it has no path and no listener, and the
    /// child reads end of input as soon as this side closes or exits.
    #[cfg(unix)]
    pub fn spawn(command: &mut Command, timeout: Duration) -> Result<Self, String> {
        let local = |error: std::io::Error| format!("process channel socket: {error}");
        let (ours, theirs) = UnixStream::pair().map_err(local)?;
        let theirs_out = theirs.try_clone().map_err(local)?;
        command
            .stdin(Stdio::from(std::os::fd::OwnedFd::from(theirs)))
            .stdout(Stdio::from(std::os::fd::OwnedFd::from(theirs_out)));
        let spawned = ProcessContainment::spawn(command);
        // The command keeps the child's ends until they are replaced, and this
        // side must hold none of them, or it never reads the child's close.
        command.stdin(Stdio::null()).stdout(Stdio::null());
        let (mut process, containment) = spawned.map_err(|error| {
            format!(
                "process {:?} could not be started: {error}",
                command.get_program()
            )
        })?;
        let ends = ours
            .try_clone()
            .and_then(|answers| ours.try_clone().map(|requests| (answers, requests)));
        let (answers, requests) = match ends {
            Ok(ends) => ends,
            Err(error) => {
                let cleanup = abort_spawn(&mut process, &containment);
                return Err(format!("{}; cleanup: {cleanup:?}", local(error)));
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
    pub fn spawn(command: &mut Command, timeout: Duration) -> Result<Self, String> {
        command.stdin(Stdio::piped()).stdout(Stdio::piped());
        let (mut process, containment) = ProcessContainment::spawn(command).map_err(|error| {
            format!(
                "process {:?} could not be started: {error}",
                command.get_program()
            )
        })?;
        let (Some(answers), Some(requests)) = (process.stdout.take(), process.stdin.take()) else {
            let cleanup = abort_spawn(&mut process, &containment);
            return Err(format!(
                "process started without both pipes; cleanup: {cleanup:?}"
            ));
        };
        Ok(Self::new(
            Box::new(answers),
            Box::new(requests),
            Some(process),
            Some(containment),
            timeout,
        ))
    }

    pub fn over_transport(
        answers: impl Read + Send + 'static,
        requests: impl Write + Send + 'static,
        timeout: Duration,
    ) -> Self {
        Self::new(Box::new(answers), Box::new(requests), None, None, timeout)
    }

    pub fn over_socket(socket: TcpStream, timeout: Duration) -> Result<Self, String> {
        let socket = InterruptibleTcp::new(socket)
            .map_err(|error| format!("configure process socket: {error}"))?;
        let answers = socket
            .try_clone()
            .map_err(|error| format!("clone response socket: {error}"))?;
        let requests = socket
            .try_clone()
            .map_err(|error| format!("clone request socket: {error}"))?;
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

    pub fn close(&mut self, shutdown: Option<String>) -> Result<Option<ExitStatus>, String> {
        if let Some(cleanup) = &self.cleanup {
            return cleanup.clone();
        }
        if self.failure.is_none() {
            if let Some(frame) = shutdown {
                let _ = self.exchange(frame);
            }
            self.remember("the process channel was shut down".to_owned());
        }
        self.cleanup(true)
    }

    pub fn abort(&mut self) -> Result<(), String> {
        self.remember("the process was aborted".to_owned());
        self.cleanup(false).map(|_| ())
    }

    pub fn remember(&mut self, reason: String) {
        if self.failure.is_none() {
            self.failure = Some(reason);
        }
    }

    // A frame the far end never answers. It returns once the frame is queued;
    // the worker writes it behind every frame queued before it.
    pub fn send_oneway(&mut self, frame: String) -> Result<(), String> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        self.transport.send(frame, false).map_err(|error| {
            self.retire(
                format!("sending a one-way message to the child failed: {error}"),
                true,
            )
        })
    }

    pub fn exchange(&mut self, frame: String) -> Result<(String, bool), String> {
        if let Some(failure) = &self.failure {
            return Err(failure.clone());
        }
        let request_deadline = Instant::now()
            .checked_add(self.timeout)
            .ok_or_else(|| "process request timeout cannot be represented".to_owned())?;
        let deadline = self
            .deadline
            .map_or(request_deadline, |limit| limit.min(request_deadline));
        if let Some(reason) = self.interrupted(deadline) {
            return Err(self.retire(reason, false));
        }
        if let Err(error) = self.transport.send(frame, true) {
            return Err(self.retire(
                format!("sending a process request to the child failed: {error}"),
                true,
            ));
        }
        loop {
            if let Some(reason) = self.interrupted(deadline) {
                return Err(self.retire(reason, false));
            }
            let remaining = deadline.saturating_duration_since(Instant::now());
            let wait = if self.cancellation.is_some() || self.child.is_some() {
                remaining.min(CANCEL_POLL)
            } else {
                remaining
            };
            match self.transport.receive(wait) {
                Ok(Ok(frame)) => {
                    if let Some(reason) = self.interrupted(deadline) {
                        return Err(self.retire(reason, false));
                    }
                    if frame.0.is_empty() {
                        return Err(self.retire(
                            "the process closed its answer stream without answering".to_owned(),
                            true,
                        ));
                    }
                    return Ok(frame);
                }
                Ok(Err(error)) => {
                    return Err(self.retire(
                        format!("exchanging a process request with the child failed: {error}"),
                        true,
                    ));
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    if let Some(child) = &mut self.child {
                        match child.try_wait() {
                            Ok(Some(_)) => {
                                let failure = self
                                    .retire("the process exited before answering".to_owned(), true);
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
                                return Err(self.retire(
                                    format!("querying the process's status failed: {error}"),
                                    false,
                                ));
                            }
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => {
                    return Err(self.retire(
                        "the process transport stopped without answering".to_owned(),
                        true,
                    ));
                }
            }
        }
    }

    fn interrupted(&self, deadline: Instant) -> Option<String> {
        if self
            .cancellation
            .as_ref()
            .is_some_and(|canceled| canceled.load(Ordering::Acquire))
        {
            return Some("the process request was canceled".to_owned());
        }
        if Instant::now() >= deadline {
            return Some(if self.deadline.is_some_and(|limit| limit <= deadline) {
                "the process exceeded its deadline".to_owned()
            } else {
                format!(
                    "the process did not answer within {} ms",
                    self.timeout.as_millis()
                )
            });
        }
        None
    }

    pub fn retire(&mut self, reason: String, allow_exit: bool) -> String {
        let cleanup = self.cleanup(allow_exit);
        let message = match cleanup {
            Ok(Some(status)) => format!("{reason}; {}", exit_description(status)),
            Ok(None) => reason,
            Err(error) => format!("{reason}; cleanup failed: {error}"),
        };
        self.remember(message.clone());
        message
    }

    fn cleanup(&mut self, allow_exit: bool) -> Result<Option<ExitStatus>, String> {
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
            errors.push(format!("shut down process socket: {error}"));
        }
        let mut status = None;
        if allow_exit && let Some(child) = &mut self.child {
            match wait_for_exit(child, deadline) {
                Ok(value) => status = value,
                Err(error) => errors.push(format!("read child exit status: {error}")),
            }
        }
        if let Some(containment) = &self.containment
            && let Err(error) = containment.terminate()
        {
            errors.push(format!("terminate process containment: {error}"));
        }
        if let Some(child) = &mut self.child {
            if status.is_none() {
                match child.try_wait() {
                    Ok(Some(value)) => status = Some(value),
                    Ok(None) => {
                        if let Err(error) = child.kill() {
                            errors.push(format!("kill process: {error}"));
                        }
                    }
                    Err(error) => errors.push(format!("read child exit status: {error}")),
                }
            }
            if status.is_none() {
                match wait_for_exit(child, Instant::now() + EXIT_GRACE) {
                    Ok(Some(value)) => status = Some(value),
                    Ok(None) => errors.push("process did not exit after termination".to_owned()),
                    Err(error) => errors.push(format!("reap process: {error}")),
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
                        errors.push(
                            "process containment remained populated after termination".to_owned(),
                        );
                        break;
                    }
                    Err(error) => {
                        errors.push(format!("verify process containment: {error}"));
                        break;
                    }
                }
            }
        }
        if let Err(error) = self.transport.join_until(cleanup_deadline) {
            errors.push(error);
        }
        let outcome = if errors.is_empty() {
            Ok(status)
        } else {
            Err(errors.join("; "))
        };
        self.cleanup = Some(outcome.clone());
        outcome
    }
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

fn abort_spawn(child: &mut Child, containment: &ProcessContainment) -> Result<(), String> {
    containment.terminate().map_err(|error| error.to_string())?;
    match wait_for_exit(child, Instant::now() + EXIT_GRACE).map_err(|error| error.to_string())? {
        Some(_) => Ok(()),
        None => Err("spawned child could not be reaped after termination".to_owned()),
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
