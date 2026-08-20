use std::{
    io::Read,
    process::{Child, ChildStderr, ChildStdout, Command, ExitStatus, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

use acacia_process_supervisor::ProcessContainment;

const POLL_INTERVAL: Duration = Duration::from_millis(10);
const DESCENDANT_EXIT_GRACE: Duration = Duration::from_millis(250);
const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);
pub(crate) const MAX_CAPTURE_BYTES_PER_STREAM: usize = 8 * 1024 * 1024;
const MAX_DISPLAY_BYTES_PER_STREAM: usize = 16 * 1024;

#[derive(Debug)]
pub(crate) struct CapturedOutput {
    pub(crate) status: ExitStatus,
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
}

pub(crate) fn run_bounded(
    command: &mut Command,
    description: &str,
    timeout: Duration,
) -> Result<CapturedOutput, String> {
    if timeout.is_zero() {
        return Err(format!("{description}: timeout must be greater than zero"));
    }
    BoundedPipeCapture::configure(command);
    let started = Instant::now();
    let (mut child, containment) =
        ProcessContainment::spawn(command).map_err(|error| format!("{description}: {error}"))?;
    let mut capture = match BoundedPipeCapture::attach(&mut child, description) {
        Ok(capture) => capture,
        Err(error) => {
            let cleanup = terminate_and_reap(&mut child, &containment, description);
            return Err(format!("{error}; cleanup: {}", cleanup_detail(&cleanup)));
        }
    };

    loop {
        if let Some(detail) = capture.poll_issue(description) {
            return Err(terminate_after_capture_failure(
                &mut child,
                &containment,
                capture,
                description,
                &detail,
            ));
        }
        match child.try_wait() {
            Ok(Some(status)) => {
                let descendant_failure =
                    contain_descendants_after_root_exit(&containment, description);
                let finished = capture.finish(description);
                let mut failures = Vec::new();
                if let Some(failure) = descendant_failure {
                    failures.push(failure);
                }
                failures.extend(finished.issues);
                if !failures.is_empty() {
                    return Err(format!(
                        "{}; stdout: {}; stderr: {}",
                        failures.join("; "),
                        display_output(&finished.stdout),
                        display_output(&finished.stderr)
                    ));
                }
                return Ok(CapturedOutput {
                    status,
                    stdout: finished.stdout,
                    stderr: finished.stderr,
                });
            }
            Ok(None) if started.elapsed() < timeout => {
                thread::sleep(POLL_INTERVAL.min(timeout.saturating_sub(started.elapsed())));
            }
            Ok(None) => {
                let containment_failures =
                    terminate_and_reap(&mut child, &containment, description);
                let finished = capture.finish(description);
                let containment = if containment_failures.is_empty() {
                    String::new()
                } else {
                    format!("; {}", containment_failures.join("; "))
                };
                let capture = finished.issue_suffix();
                return Err(format!(
                    "{description} timed out after {} ms{containment}{capture}; stdout: {}; \
                     stderr: {}",
                    timeout.as_millis(),
                    display_output(&finished.stdout),
                    display_output(&finished.stderr)
                ));
            }
            Err(error) => {
                let cleanup = terminate_and_reap(&mut child, &containment, description);
                let finished = capture.finish(description);
                return Err(format!(
                    "{description}: query child status: {error}; cleanup: {};{} stdout: {}; \
                     stderr: {}",
                    cleanup_detail(&cleanup),
                    finished.issue_suffix(),
                    display_output(&finished.stdout),
                    display_output(&finished.stderr)
                ));
            }
        }
    }
}

fn terminate_after_capture_failure(
    child: &mut std::process::Child,
    containment: &ProcessContainment,
    capture: BoundedPipeCapture,
    description: &str,
    detail: &str,
) -> String {
    let cleanup = terminate_and_reap(child, containment, description);
    let finished = capture.finish(description);
    format!(
        "{detail}; cleanup: {};{} stdout: {}; stderr: {}",
        cleanup_detail(&cleanup),
        finished.issue_suffix_except(detail),
        display_output(&finished.stdout),
        display_output(&finished.stderr)
    )
}

pub(crate) fn display_output(bytes: &[u8]) -> String {
    let preview_length = bytes.len().min(MAX_DISPLAY_BYTES_PER_STREAM);
    let output = String::from_utf8_lossy(&bytes[..preview_length]);
    let trimmed = output.trim();
    if trimmed.is_empty() {
        "<empty>".to_owned()
    } else if bytes.len() > preview_length {
        format!(
            "{trimmed} [truncated; {} additional bytes captured]",
            bytes.len() - preview_length
        )
    } else {
        trimmed.to_owned()
    }
}

fn contain_descendants_after_root_exit(
    containment: &ProcessContainment,
    description: &str,
) -> Option<String> {
    if wait_for_containment_empty(containment, DESCENDANT_EXIT_GRACE).is_ok() {
        return None;
    }
    let terminate = containment.terminate();
    let drained = wait_for_containment_empty(containment, CLEANUP_TIMEOUT);
    Some(format!(
        "{description}: root exited while descendant processes remained; \
         forced containment termination={terminate:?}; containment-drain={drained:?}"
    ))
}

fn terminate_and_reap(
    child: &mut std::process::Child,
    containment: &ProcessContainment,
    description: &str,
) -> Vec<String> {
    let mut failures = Vec::new();
    if let Err(error) = containment.terminate() {
        failures.push(format!("terminate process containment: {error}"));
    }
    if let Err(error) = child.kill() {
        failures.push(format!("force-kill root: {error}"));
    }
    let deadline = Instant::now() + CLEANUP_TIMEOUT;
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(None) => {
                failures.push(format!(
                    "{description}: root did not reap within {CLEANUP_TIMEOUT:?}"
                ));
                break;
            }
            Err(error) => {
                failures.push(format!("{description}: reap root: {error}"));
                break;
            }
        }
    }
    if let Err(error) = wait_for_containment_empty(containment, CLEANUP_TIMEOUT) {
        failures.push(format!("{description}: {error}"));
    }
    failures
}

fn wait_for_containment_empty(
    containment: &ProcessContainment,
    timeout: Duration,
) -> Result<(), String> {
    let deadline = Instant::now() + timeout;
    loop {
        match containment.is_empty() {
            Ok(true) => return Ok(()),
            Ok(false) if Instant::now() < deadline => thread::sleep(POLL_INTERVAL),
            Ok(false) => {
                return Err(format!(
                    "process containment did not empty within {timeout:?}"
                ))
            }
            Err(error) => return Err(format!("inspect process containment: {error}")),
        }
    }
}

fn cleanup_detail(failures: &[String]) -> String {
    if failures.is_empty() {
        "complete".to_owned()
    } else {
        failures.join("; ")
    }
}

fn capture_limit_detail(description: &str, stream: CaptureStream) -> String {
    format!(
        "{description}: child {} exceeded the {}-byte capture limit",
        stream.name(),
        MAX_CAPTURE_BYTES_PER_STREAM
    )
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum CaptureStream {
    Stdout,
    Stderr,
}

impl CaptureStream {
    const fn name(self) -> &'static str {
        match self {
            Self::Stdout => "stdout",
            Self::Stderr => "stderr",
        }
    }
}

struct StreamCapture {
    bytes: Vec<u8>,
    overflowed: bool,
    failure: Option<String>,
}

impl StreamCapture {
    fn failed(bytes: Vec<u8>, error: impl Into<String>) -> Self {
        Self {
            bytes,
            overflowed: false,
            failure: Some(error.into()),
        }
    }
}

struct CaptureEvent {
    stream: CaptureStream,
    capture: StreamCapture,
}

pub(crate) struct BoundedPipeCapture {
    receiver: Receiver<CaptureEvent>,
    stdout: Option<StreamCapture>,
    stderr: Option<StreamCapture>,
    readers: Vec<JoinHandle<()>>,
    channel_disconnected: bool,
}

impl BoundedPipeCapture {
    pub(crate) fn configure(command: &mut Command) {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    }

    pub(crate) fn attach(child: &mut Child, description: &str) -> Result<Self, String> {
        let stdout = child.stdout.take().ok_or_else(|| {
            format!("{description}: child stdout pipe was not available after spawn")
        })?;
        let stderr = child.stderr.take().ok_or_else(|| {
            format!("{description}: child stderr pipe was not available after spawn")
        })?;
        Self::from_pipes(stdout, stderr, description)
    }

    pub(crate) fn from_pipes(
        stdout: ChildStdout,
        stderr: ChildStderr,
        description: &str,
    ) -> Result<Self, String> {
        let (sender, receiver) = mpsc::channel();
        let stdout_sender = sender.clone();
        let stdout_reader = thread::Builder::new()
            .name("acacia-capture-stdout".to_owned())
            .spawn(move || {
                let capture = read_bounded_pipe(stdout);
                let _ = stdout_sender.send(CaptureEvent {
                    stream: CaptureStream::Stdout,
                    capture,
                });
            })
            .map_err(|error| format!("{description}: start stdout capture reader: {error}"))?;
        let stderr_reader = match thread::Builder::new()
            .name("acacia-capture-stderr".to_owned())
            .spawn(move || {
                let capture = read_bounded_pipe(stderr);
                let _ = sender.send(CaptureEvent {
                    stream: CaptureStream::Stderr,
                    capture,
                });
            }) {
            Ok(reader) => reader,
            Err(error) => {
                drop(stdout_reader);
                return Err(format!(
                    "{description}: start stderr capture reader: {error}"
                ));
            }
        };
        Ok(Self {
            receiver,
            stdout: None,
            stderr: None,
            readers: vec![stdout_reader, stderr_reader],
            channel_disconnected: false,
        })
    }

    pub(crate) fn poll_issue(&mut self, description: &str) -> Option<String> {
        self.drain_available();
        self.issue(description)
    }

    pub(crate) fn finish(mut self, description: &str) -> BoundedPipeOutput {
        let deadline = Instant::now() + CLEANUP_TIMEOUT;
        self.drain_available();
        while !self.complete() && !self.channel_disconnected {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            match self
                .receiver
                .recv_timeout(deadline.saturating_duration_since(now))
            {
                Ok(event) => self.record(event),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => self.channel_disconnected = true,
            }
        }

        let capture_complete = self.complete();
        let mut reader_failures = Vec::new();
        for reader in std::mem::take(&mut self.readers) {
            if (capture_complete || reader.is_finished()) && reader.join().is_err() {
                reader_failures.push(format!(
                    "{description}: child output capture reader panicked"
                ));
            }
        }

        let capture_wait_timed_out = !self.complete() && !self.channel_disconnected;
        let mut failures = reader_failures;
        if capture_wait_timed_out {
            failures.push(format!(
                "{description}: child output pipes did not close within {CLEANUP_TIMEOUT:?}"
            ));
        }
        if self.channel_disconnected && !self.complete() {
            failures.push(format!(
                "{description}: child output capture channel disconnected before both streams \
                 completed"
            ));
        }

        let stdout = self
            .stdout
            .take()
            .unwrap_or_else(|| StreamCapture::failed(Vec::new(), "capture did not complete"));
        let stderr = self
            .stderr
            .take()
            .unwrap_or_else(|| StreamCapture::failed(Vec::new(), "capture did not complete"));
        if let Some(failure) = stdout.failure {
            failures.push(format!(
                "{description}: child stdout capture failed: {failure}"
            ));
        }
        if let Some(failure) = stderr.failure {
            failures.push(format!(
                "{description}: child stderr capture failed: {failure}"
            ));
        }
        if stdout.overflowed {
            failures.push(capture_limit_detail(description, CaptureStream::Stdout));
        }
        if stderr.overflowed {
            failures.push(capture_limit_detail(description, CaptureStream::Stderr));
        }
        BoundedPipeOutput {
            stdout: stdout.bytes,
            stderr: stderr.bytes,
            issues: failures,
        }
    }

    fn drain_available(&mut self) {
        loop {
            match self.receiver.try_recv() {
                Ok(event) => self.record(event),
                Err(TryRecvError::Empty) => return,
                Err(TryRecvError::Disconnected) => {
                    self.channel_disconnected = true;
                    return;
                }
            }
        }
    }

    fn record(&mut self, event: CaptureEvent) {
        let slot = match event.stream {
            CaptureStream::Stdout => &mut self.stdout,
            CaptureStream::Stderr => &mut self.stderr,
        };
        if slot.is_none() {
            *slot = Some(event.capture);
        }
    }

    fn complete(&self) -> bool {
        self.stdout.is_some() && self.stderr.is_some()
    }

    fn issue(&self, description: &str) -> Option<String> {
        for (stream, capture) in [
            (CaptureStream::Stdout, self.stdout.as_ref()),
            (CaptureStream::Stderr, self.stderr.as_ref()),
        ] {
            if let Some(capture) = capture {
                if capture.overflowed {
                    return Some(capture_limit_detail(description, stream));
                }
                if let Some(failure) = &capture.failure {
                    return Some(format!(
                        "{description}: child {} capture failed: {failure}",
                        stream.name()
                    ));
                }
            }
        }
        if self.channel_disconnected && !self.complete() {
            return Some(format!(
                "{description}: child output capture channel disconnected before both streams \
                 completed"
            ));
        }
        None
    }
}

#[derive(Debug)]
pub(crate) struct BoundedPipeOutput {
    pub(crate) stdout: Vec<u8>,
    pub(crate) stderr: Vec<u8>,
    pub(crate) issues: Vec<String>,
}

impl BoundedPipeOutput {
    fn issue_suffix(&self) -> String {
        if self.issues.is_empty() {
            String::new()
        } else {
            format!("; capture: {}", self.issues.join("; "))
        }
    }

    fn issue_suffix_except(&self, existing: &str) -> String {
        let issues = self
            .issues
            .iter()
            .filter(|issue| issue.as_str() != existing)
            .cloned()
            .collect::<Vec<_>>();
        if issues.is_empty() {
            String::new()
        } else {
            format!("; capture: {}", issues.join("; "))
        }
    }
}

fn read_bounded_pipe(mut reader: impl Read) -> StreamCapture {
    let mut bytes = Vec::with_capacity(MAX_CAPTURE_BYTES_PER_STREAM);
    let mut buffer = [0_u8; 8192];
    while bytes.len() < MAX_CAPTURE_BYTES_PER_STREAM {
        let remaining = MAX_CAPTURE_BYTES_PER_STREAM - bytes.len();
        let read_length = remaining.min(buffer.len());
        match reader.read(&mut buffer[..read_length]) {
            Ok(0) => {
                return StreamCapture {
                    bytes,
                    overflowed: false,
                    failure: None,
                }
            }
            Ok(read) => bytes.extend_from_slice(&buffer[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return StreamCapture::failed(bytes, format!("read child output pipe: {error}"))
            }
        }
    }

    let mut overflow_marker = [0_u8; 1];
    loop {
        match reader.read(&mut overflow_marker) {
            Ok(0) => {
                return StreamCapture {
                    bytes,
                    overflowed: false,
                    failure: None,
                }
            }
            Ok(_) => {
                return StreamCapture {
                    bytes,
                    overflowed: true,
                    failure: None,
                }
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return StreamCapture::failed(bytes, format!("read child output pipe: {error}"))
            }
        }
    }
}

#[cfg(test)]
#[path = "tests/bounded_process/mod.rs"]
mod tests;
