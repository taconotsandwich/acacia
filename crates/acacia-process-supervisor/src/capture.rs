use std::{
    fmt,
    io::Read,
    process::{Child, ChildStderr, ChildStdout, Command, Stdio},
    sync::mpsc::{self, Receiver, RecvTimeoutError, TryRecvError},
    thread::{self, JoinHandle},
    time::{Duration, Instant},
};

const CLEANUP_TIMEOUT: Duration = Duration::from_secs(5);

#[cfg(test)]
#[path = "tests/capture.rs"]
mod tests;

pub const MAX_CAPTURE_BYTES_PER_STREAM: usize = 8 * 1024 * 1024;
pub(super) const MAX_DISPLAY_BYTES_PER_STREAM: usize = 16 * 1024;

pub fn display_output(bytes: &[u8]) -> String {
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

pub(super) struct StreamCapture {
    pub(super) bytes: Vec<u8>,
    pub(super) overflowed: bool,
    pub(super) failure: Option<String>,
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

/// Why attaching bounded output capture to a child process failed.
#[derive(Debug)]
pub enum PipeCaptureError {
    MissingStdoutPipe {
        description: String,
    },
    MissingStderrPipe {
        description: String,
    },
    SpawnStdoutReader {
        description: String,
        source: std::io::Error,
    },
    SpawnStderrReader {
        description: String,
        source: std::io::Error,
    },
}

impl fmt::Display for PipeCaptureError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::MissingStdoutPipe { description } => {
                write!(
                    formatter,
                    "{description}: child stdout pipe was not available after spawn"
                )
            }
            Self::MissingStderrPipe { description } => {
                write!(
                    formatter,
                    "{description}: child stderr pipe was not available after spawn"
                )
            }
            Self::SpawnStdoutReader { description, source } => {
                write!(formatter, "{description}: start stdout capture reader: {source}")
            }
            Self::SpawnStderrReader { description, source } => {
                write!(formatter, "{description}: start stderr capture reader: {source}")
            }
        }
    }
}

impl std::error::Error for PipeCaptureError {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Self::SpawnStdoutReader { source, .. } | Self::SpawnStderrReader { source, .. } => Some(source),
            Self::MissingStdoutPipe { .. } | Self::MissingStderrPipe { .. } => None,
        }
    }
}

pub struct BoundedPipeCapture {
    receiver: Receiver<CaptureEvent>,
    stdout: Option<StreamCapture>,
    stderr: Option<StreamCapture>,
    readers: Vec<JoinHandle<()>>,
    channel_disconnected: bool,
}

impl BoundedPipeCapture {
    pub fn configure(command: &mut Command) {
        command.stdout(Stdio::piped()).stderr(Stdio::piped());
    }

    pub fn attach(child: &mut Child, description: &str) -> Result<Self, PipeCaptureError> {
        let stdout = child.stdout.take().ok_or_else(|| PipeCaptureError::MissingStdoutPipe {
            description: description.to_owned(),
        })?;
        let stderr = child.stderr.take().ok_or_else(|| PipeCaptureError::MissingStderrPipe {
            description: description.to_owned(),
        })?;
        Self::from_pipes(stdout, stderr, description)
    }

    pub fn from_pipes(stdout: ChildStdout, stderr: ChildStderr, description: &str) -> Result<Self, PipeCaptureError> {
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
            .map_err(|source| PipeCaptureError::SpawnStdoutReader {
                description: description.to_owned(),
                source,
            })?;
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
            Err(source) => {
                drop(stdout_reader);
                return Err(PipeCaptureError::SpawnStderrReader {
                    description: description.to_owned(),
                    source,
                });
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

    pub fn poll_issue(&mut self, description: &str) -> Option<String> {
        self.drain_available();
        self.issue(description)
    }

    pub fn finish(mut self, description: &str) -> BoundedPipeOutput {
        let deadline = Instant::now() + CLEANUP_TIMEOUT;
        self.drain_available();
        while !self.complete() && !self.channel_disconnected {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            match self.receiver.recv_timeout(deadline.saturating_duration_since(now)) {
                Ok(event) => self.record(event),
                Err(RecvTimeoutError::Timeout) => break,
                Err(RecvTimeoutError::Disconnected) => self.channel_disconnected = true,
            }
        }

        let capture_complete = self.complete();
        let mut reader_failures = Vec::new();
        for reader in std::mem::take(&mut self.readers) {
            if (capture_complete || reader.is_finished()) && reader.join().is_err() {
                reader_failures.push(format!("{description}: child output capture reader panicked"));
            }
        }

        let capture_wait_timed_out = !self.complete() && !self.channel_disconnected;
        let readers_finished = reader_failures.is_empty();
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
            failures.push(format!("{description}: child stdout capture failed: {failure}"));
        }
        if let Some(failure) = stderr.failure {
            failures.push(format!("{description}: child stderr capture failed: {failure}"));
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
            cleanup_complete: capture_complete && readers_finished,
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
pub struct BoundedPipeOutput {
    pub cleanup_complete: bool,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    pub issues: Vec<String>,
}

pub(super) fn read_bounded_pipe(mut reader: impl Read) -> StreamCapture {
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
                };
            }
            Ok(read) => bytes.extend_from_slice(&buffer[..read]),
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return StreamCapture::failed(bytes, format!("read child output pipe: {error}"));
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
                };
            }
            Ok(_) => {
                return StreamCapture {
                    bytes,
                    overflowed: true,
                    failure: None,
                };
            }
            Err(error) if error.kind() == std::io::ErrorKind::Interrupted => {}
            Err(error) => {
                return StreamCapture::failed(bytes, format!("read child output pipe: {error}"));
            }
        }
    }
}
