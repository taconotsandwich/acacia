//! The pipes behind an [`IpcPlayBackend`](super::IpcPlayBackend): framing,
//! request ids, and the child process at the far end.
//!
//! Everything about a play child that is not a trait method lives here. A call
//! is a line out and a line back, and the interesting part is what happens when
//! the line back does not come: the channel consults the child, keeps what it
//! learned, and refuses every later call with it rather than writing into a pipe
//! nobody reads.

use std::io::{self, BufRead, BufReader, Read, Write};
use std::process::{Child, ExitStatus};
use std::time::{Duration, Instant};

use crate::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};
use crate::PlayError;

/// How long a child whose pipes are gone is given to finish exiting before it is
/// killed.
///
/// Bounded on purpose: this wait happens inside an ordinary trait call, so a
/// child that closed a pipe and then refused to exit must fail that call rather
/// than hang the host in it.
const EXIT_GRACE: Duration = Duration::from_secs(2);

/// How often the grace period looks at the child.
const EXIT_POLL: Duration = Duration::from_millis(5);

/// The pipes to one child, the ids sent over them, and the failure that retired
/// them.
pub(super) struct Channel {
    reader: BufReader<Box<dyn Read>>,
    writer: Box<dyn Write>,
    /// Absent for a transport that is not a process of ours, which is what the
    /// in-memory tests use.
    child: Option<Child>,
    /// The id the next request will carry. Ids only ever count up, so an answer
    /// carrying an older id is an answer to a call that is over.
    next_id: u64,
    /// Set once the wire is no longer trustworthy. Every later call reports it
    /// instead of touching the pipes again.
    failure: Option<String>,
}

impl Channel {
    /// Take over an open transport, and the process behind it when there is one.
    pub(super) fn new(
        answers: Box<dyn Read>,
        requests: Box<dyn Write>,
        child: Option<Child>,
    ) -> Self {
        Self {
            reader: BufReader::new(answers),
            writer: requests,
            child,
            next_id: 1,
            failure: None,
        }
    }

    /// Write one request and read the answer that echoes its id.
    pub(super) fn call(&mut self, request: Request) -> Result<Response, PlayError> {
        if let Some(failure) = self.failure.as_deref() {
            return Err(PlayError::backend(failure.to_owned()));
        }
        let id = self.next_id;
        self.next_id += 1;

        let frame = match ipc::encode(&RequestEnvelope { id, request }) {
            Ok(frame) => frame,
            // Nothing was written, so the wire is still good: this is one call
            // failing, not the channel.
            Err(error) => {
                return Err(PlayError::backend(format!(
                    "a play request could not be encoded: {error}"
                )))
            }
        };
        if let Err(error) = self.write_frame(&frame) {
            return Err(self.retire_lost_child(format!(
                "sending a play request to the child failed: {error}"
            )));
        }

        let (line, complete) = match self.read_frame() {
            Ok(frame) => frame,
            Err(error) => {
                return Err(self
                    .retire_lost_child(format!("reading the play child's answer failed: {error}")))
            }
        };
        if line.is_empty() {
            return Err(self.retire_lost_child(
                "the play child closed its answer stream without answering".to_owned(),
            ));
        }
        let envelope: ResponseEnvelope = match ipc::decode(&line) {
            Ok(envelope) => envelope,
            Err(error) => {
                let reason =
                    format!("the play child sent an answer that is not a response frame: {error}");
                // A whole line that does not decode leaves the stream in sync
                // but the child untrustworthy; a truncated one means the stream
                // ended mid-answer and the child is on its way out.
                return Err(if complete {
                    self.retire(reason)
                } else {
                    self.retire_lost_child(reason)
                });
            }
        };

        // An `Invalid` answer is the child reporting that it could not read a
        // frame at all. It has no id to echo and its service loop stays open, so
        // the call fails and the channel lives.
        if let Response::Invalid(message) = &envelope.response {
            return Err(PlayError::backend(format!(
                "the play child rejected a request frame: {message}"
            )));
        }
        if envelope.id != Some(id) {
            let reason = match envelope.id {
                Some(other) => format!(
                    "the play child answered request {id} with the answer to request {other}"
                ),
                None => format!("the play child answered request {id} with an untagged answer"),
            };
            return Err(self.retire(reason));
        }
        Ok(envelope.response)
    }

    /// Send the shutdown request and make sure no child outlives this channel.
    ///
    /// The exchange is best effort: what matters is that the process is gone,
    /// and a child that will not leave its loop is killed rather than waited on.
    pub(super) fn close(&mut self) -> Option<ExitStatus> {
        if self.failure.is_none() {
            let id = self.next_id;
            self.next_id += 1;
            if let Ok(frame) = ipc::encode(&RequestEnvelope {
                id,
                request: Request::Shutdown,
            }) {
                if self.write_frame(&frame).is_ok() {
                    // The acknowledgement is of no further use, and end of
                    // stream answers the question just as well.
                    let _ = self.read_frame();
                }
            }
            self.failure = Some("the play child was shut down".to_owned());
        }
        // Closing this end of the child's input is the other way out of its
        // service loop, for a child that ignored the request.
        self.writer = Box::new(io::sink());
        self.child.take().as_mut().and_then(reap)
    }

    /// Keep `reason` as the failure a later call reports, if none is kept yet.
    ///
    /// The first failure is the one worth reporting: what follows it is a
    /// consequence.
    pub(super) fn remember(&mut self, reason: String) {
        if self.failure.is_none() {
            self.failure = Some(reason);
        }
    }

    /// Retire the channel over a failure that left the child running.
    fn retire(&mut self, reason: String) -> PlayError {
        let fate = self
            .child
            .as_mut()
            .and_then(|child| child.try_wait().ok().flatten())
            .map(exit_description);
        self.fail(reason, fate)
    }

    /// Retire the channel over a failure that means the child's pipes are gone,
    /// which is what makes waiting for its exit worth doing.
    fn retire_lost_child(&mut self, reason: String) -> PlayError {
        let fate = self.child.as_mut().map(|child| match reap(child) {
            Some(status) => exit_description(status),
            None => "the play child's exit status could not be read".to_owned(),
        });
        self.fail(reason, fate)
    }

    fn fail(&mut self, reason: String, fate: Option<String>) -> PlayError {
        let message = match fate {
            Some(fate) => format!("{reason}; {fate}"),
            None => reason,
        };
        self.remember(message.clone());
        PlayError::backend(message)
    }

    fn write_frame(&mut self, frame: &str) -> io::Result<()> {
        self.writer.write_all(frame.as_bytes())?;
        self.writer.flush()
    }

    /// Read one answer frame, and say whether it arrived whole.
    ///
    /// Bytes rather than text, like the child's own loop: a child that writes
    /// something that is not even text must fail the call it was answering, not
    /// the read underneath it. An empty frame is end of stream; a frame without
    /// its newline is one the stream ended in the middle of.
    fn read_frame(&mut self) -> io::Result<(String, bool)> {
        let mut line = Vec::new();
        self.reader.read_until(b'\n', &mut line)?;
        let complete = line.last() == Some(&b'\n');
        Ok((String::from_utf8_lossy(&line).into_owned(), complete))
    }
}

/// Wait for `child` to finish, killing it once the grace period is up.
///
/// Killing a child that will not exit is what keeps this bounded, and a child
/// that reached here has already lost its pipes or its host: there is nothing
/// left for it to finish doing.
fn reap(child: &mut Child) -> Option<ExitStatus> {
    let deadline = Instant::now() + EXIT_GRACE;
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Some(status),
            Ok(None) => {}
            Err(_) => return None,
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(EXIT_POLL);
    }
    let _ = child.kill();
    child.wait().ok()
}

/// How a child ended, in the words a failed call reports.
fn exit_description(status: ExitStatus) -> String {
    match status.code() {
        Some(code) => format!("the play child exited with status {code}"),
        None => format!("the play child was killed by a signal ({status})"),
    }
}

/// Written out because the pipes have no debug form worth printing: what a host
/// wants to see is which process it is talking to and whether that is over.
impl std::fmt::Debug for Channel {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter
            .debug_struct("Channel")
            .field("child", &self.child.as_ref().map(Child::id))
            .field("calls", &(self.next_id - 1))
            .field("failure", &self.failure)
            .finish()
    }
}
