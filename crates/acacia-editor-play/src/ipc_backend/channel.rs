use std::process::ExitStatus;
use std::sync::{Arc, atomic::AtomicBool};
use std::time::Instant;

use acacia_process_supervisor::{LineChannel, StderrLines};

use crate::PlayError;
use crate::ipc::{self, Request, RequestEnvelope, Response, ResponseEnvelope};

#[derive(Debug)]
pub(super) struct Channel {
    transport: LineChannel,
    next_id: u64,
}

impl Channel {
    pub(super) fn new(transport: LineChannel) -> Self {
        Self { transport, next_id: 1 }
    }

    pub(super) fn set_cancellation(&mut self, canceled: Arc<AtomicBool>) {
        self.transport.set_cancellation(canceled);
    }

    pub(super) fn set_deadline(&mut self, deadline: Instant) {
        self.transport.set_deadline(deadline);
    }

    pub(super) fn child_id(&self) -> Option<u32> {
        self.transport.child_id()
    }

    pub(super) fn takes_requests(&self) -> bool {
        self.transport.takes_requests()
    }

    /// The standard error lines read since the last call, and whether the child
    /// has ended, so that no more follow.
    pub(super) fn take_stderr_lines(&mut self) -> (StderrLines, bool) {
        (self.transport.take_stderr_lines(), self.transport.has_ended())
    }

    pub(super) fn call(&mut self, request: Request) -> Result<Response, PlayError> {
        let frame = self.encode(request)?;
        let id = self.next_id - 1;
        let (line, complete) = self
            .transport
            .exchange(frame)
            .map_err(|error| PlayError::backend(error.to_string()))?;
        let envelope: ResponseEnvelope = match ipc::decode(&line) {
            Ok(envelope) => envelope,
            Err(error) => {
                return Err(PlayError::backend(self.transport.retire(
                    format!("the play child sent an answer that is not a response frame: {error}"),
                    !complete,
                )));
            }
        };
        if let Response::Invalid(message) = &envelope.response {
            return Err(PlayError::backend(match envelope.id {
                Some(_) => format!("the play child has no answer to give: {message}"),
                None => format!("the play child rejected a request frame: {message}"),
            }));
        }
        if envelope.id != Some(id) {
            let reason = match envelope.id {
                Some(other) => format!("the play child answered request {id} with the answer to request {other}"),
                None => format!("the play child answered request {id} with an untagged answer"),
            };
            return Err(PlayError::backend(self.transport.retire(reason, false)));
        }
        Ok(envelope.response)
    }

    /// Queue a request the child never answers. It takes no id, so the ids of
    /// the calls around it stay in step with their answers.
    pub(super) fn send_oneway(&mut self, request: Request) -> Result<(), PlayError> {
        let frame = ipc::encode(&RequestEnvelope::oneway(request))
            .map_err(|error| PlayError::backend(format!("a play request could not be encoded: {error}")))?;
        self.transport
            .send_oneway(frame)
            .map_err(|error| PlayError::backend(error.to_string()))
    }

    pub(super) fn close(&mut self) -> Result<Option<ExitStatus>, PlayError> {
        let shutdown = self.encode(Request::Shutdown)?;
        self.transport
            .close(Some(shutdown))
            .map_err(|error| PlayError::backend(error.to_string()))
    }

    pub(super) fn abort(&mut self) -> Result<(), PlayError> {
        self.transport
            .abort()
            .map_err(|error| PlayError::backend(error.to_string()))
    }

    pub(super) fn remember(&mut self, reason: String) {
        self.transport.remember(reason);
    }

    fn encode(&mut self, request: Request) -> Result<String, PlayError> {
        let id = self.next_id;
        let frame = ipc::encode(&RequestEnvelope::call(id, request))
            .map_err(|error| PlayError::backend(format!("a play request could not be encoded: {error}")))?;
        self.next_id += 1;
        Ok(frame)
    }
}
