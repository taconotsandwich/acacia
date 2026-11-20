//! The client's thread: it finds the service, connects, and has one request on
//! the wire at a time, which is all the service reads anyway. Sockets wait in
//! short ticks so that a client being dropped is noticed within one.

use std::collections::VecDeque;
use std::io::{self, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, RecvTimeoutError, TryRecvError};
use std::time::{Duration, Instant};

use acacia_audio::{
    AudioLiveCommand, AudioLiveEdit, AudioLiveEditResult, AudioLiveErrorCode, AudioLiveOutcome,
    AudioLiveRequest, AudioLiveResponse, MAX_AUDIO_INSPECTION_BYTES,
};

use super::client::{
    LiveCommandId, LiveCommandState, LiveObservation, LiveOptions, LiveStatus, MIN_INSPECT_EVERY,
    Mailbox,
};
use super::endpoint::{LiveEndpoint, read_endpoint};

const IO_TICK: Duration = Duration::from_millis(20);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(1);
/// An inspection at its limit, plus the response around it.
const MAX_RESPONSE_BYTES: usize = MAX_AUDIO_INSPECTION_BYTES + 64 * 1024;

pub(super) enum Source {
    Project(PathBuf),
    Fixed(LiveEndpoint),
}

impl Source {
    fn endpoint(&self) -> Result<Option<LiveEndpoint>, String> {
        match self {
            Self::Project(root) => read_endpoint(root),
            Self::Fixed(endpoint) => Ok(Some(endpoint.clone())),
        }
    }
}

pub(super) struct QueuedEdit {
    pub(super) id: LiveCommandId,
    pub(super) runtime: u64,
    pub(super) edit: AudioLiveEdit,
}

/// Why a connection ended.
enum Ended {
    /// The client was dropped.
    Stopped,
    /// The service refused the token.
    Refused,
    Lost(String),
}

pub(super) struct Worker {
    source: Source,
    options: LiveOptions,
    edits: Receiver<QueuedEdit>,
    mailbox: Arc<Mailbox>,
    stop: Arc<AtomicBool>,
    next_request: u64,
    sequence: u64,
    /// The token a service refused, not to be offered to it again.
    refused: Option<String>,
}

impl Worker {
    pub(super) fn new(
        source: Source,
        mut options: LiveOptions,
        edits: Receiver<QueuedEdit>,
        mailbox: Arc<Mailbox>,
        stop: Arc<AtomicBool>,
    ) -> Self {
        options.inspect_every = options.inspect_every.max(MIN_INSPECT_EVERY);
        Self {
            source,
            options,
            edits,
            mailbox,
            stop,
            next_request: 0,
            sequence: 0,
            refused: None,
        }
    }

    pub(super) fn run(mut self) {
        while !self.stopped() {
            match self.attempt() {
                Err(Ended::Stopped) => return,
                Err(Ended::Refused) => {}
                Ok(()) => self.status(LiveStatus::Waiting { reason: None }),
                Err(Ended::Lost(reason)) => self.status(LiveStatus::Waiting {
                    reason: Some(reason),
                }),
            }
            self.pause();
        }
    }

    fn stopped(&self) -> bool {
        self.stop.load(Ordering::Acquire)
    }

    fn status(&self, status: LiveStatus) {
        self.mailbox
            .with(|published| published.status = Some(status));
    }

    fn answer(&self, id: LiveCommandId, state: LiveCommandState) {
        self.mailbox
            .with(|published| published.commands.push((id, state)));
    }

    /// Wait before looking again. No edit can be sent meanwhile, so each one
    /// that arrives is answered at once rather than held for a game it was not
    /// made for.
    fn pause(&self) {
        let until = Instant::now() + self.options.retry_every;
        while let Some(left) = until.checked_duration_since(Instant::now()) {
            match self.edits.recv_timeout(left) {
                Ok(edit) => self.answer(
                    edit.id,
                    LiveCommandState::Lost {
                        reason: "The game's audio is not connected.".to_owned(),
                    },
                ),
                Err(RecvTimeoutError::Timeout | RecvTimeoutError::Disconnected) => return,
            }
        }
    }

    /// Find the service and stay with it until the connection ends. `Ok` means
    /// there is none to be found.
    fn attempt(&mut self) -> Result<(), Ended> {
        let Some(endpoint) = self.source.endpoint().map_err(Ended::Lost)? else {
            self.refused = None;
            return Ok(());
        };
        if self.refused.as_ref() == Some(&endpoint.token) {
            return Err(Ended::Refused);
        }
        self.status(LiveStatus::Connecting);
        let stream = TcpStream::connect_timeout(&endpoint.address, CONNECT_TIMEOUT)
            .and_then(|stream| {
                stream.set_nodelay(true)?;
                stream.set_read_timeout(Some(IO_TICK))?;
                stream.set_write_timeout(Some(IO_TICK))?;
                Ok(stream)
            })
            .map_err(|error| Ended::Lost(format!("{}: {error}", endpoint.address)))?;
        let result = Connection {
            worker: self,
            stream,
            token: endpoint.token.clone(),
            runtime: 0,
            last_inspection: None,
            accepted: VecDeque::new(),
        }
        .serve();
        if matches!(result, Err(Ended::Refused)) {
            self.refused = Some(endpoint.token);
        }
        result
    }
}

struct Connection<'a> {
    worker: &'a mut Worker,
    stream: TcpStream,
    token: String,
    runtime: u64,
    last_inspection: Option<Instant>,
    /// Edits taken since the last snapshot, whose effect none has shown yet.
    accepted: VecDeque<(LiveCommandId, AudioLiveEditResult)>,
}

impl Connection<'_> {
    fn serve(mut self) -> Result<(), Ended> {
        loop {
            if self.worker.stopped() {
                return Err(Ended::Stopped);
            }
            // Serve an edit even when slow inspections are always overdue.
            match self.worker.edits.try_recv() {
                Ok(edit) => self.edit(edit)?,
                Err(TryRecvError::Empty) => {}
                Err(TryRecvError::Disconnected) => return Err(Ended::Stopped),
            }
            let wait = self.inspection_due_in();
            if wait.is_zero() {
                self.inspect()?;
                continue;
            }
            match self.worker.edits.recv_timeout(wait) {
                Ok(edit) => self.edit(edit)?,
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return Err(Ended::Stopped),
            }
        }
    }

    fn inspection_due_in(&self) -> Duration {
        self.last_inspection.map_or(Duration::ZERO, |at| {
            self.worker
                .options
                .inspect_every
                .saturating_sub(at.elapsed())
        })
    }

    fn inspect(&mut self) -> Result<(), Ended> {
        self.last_inspection = Some(Instant::now());
        let response = self.exchange(AudioLiveCommand::Inspect)?;
        match response.outcome {
            AudioLiveOutcome::Snapshot { snapshot } => {
                self.runtime = response.runtime;
                self.worker.sequence += 1;
                let sequence = self.worker.sequence;
                let observation = Arc::new(LiveObservation {
                    sequence,
                    runtime: response.runtime,
                    received_at: Instant::now(),
                    snapshot,
                });
                let observed: Vec<_> = self
                    .accepted
                    .drain(..)
                    .map(|(id, result)| (id, LiveCommandState::Observed { result, sequence }))
                    .collect();
                self.worker.mailbox.with(|published| {
                    published.observation = Some(observation);
                    published.commands.extend(observed);
                    published.status = Some(LiveStatus::Connected {
                        runtime: response.runtime,
                    });
                });
                Ok(())
            }
            AudioLiveOutcome::Error {
                code: AudioLiveErrorCode::Unauthorized,
                message,
            } => Err(self.refuse(message)),
            AudioLiveOutcome::Error { message, .. } => Err(Ended::Lost(message)),
            AudioLiveOutcome::Applied { .. } => Err(Ended::Lost(
                "The service answered an inspection with an edit.".to_owned(),
            )),
        }
    }

    fn refuse(&self, message: String) -> Ended {
        self.worker.status(LiveStatus::Refused { message });
        Ended::Refused
    }

    fn edit(&mut self, queued: QueuedEdit) -> Result<(), Ended> {
        let response = self.exchange(AudioLiveCommand::Edit {
            runtime: queued.runtime,
            edit: queued.edit,
        });
        let response = match response {
            Ok(response) => response,
            Err(ended) => {
                let reason = match &ended {
                    Ended::Lost(reason) => reason.clone(),
                    _ => "The connection closed.".to_owned(),
                };
                self.worker
                    .answer(queued.id, LiveCommandState::Lost { reason });
                return Err(ended);
            }
        };
        match response.outcome {
            AudioLiveOutcome::Applied { result } => {
                self.worker.answer(
                    queued.id,
                    LiveCommandState::Accepted {
                        result: result.clone(),
                    },
                );
                self.accepted.push_back((queued.id, result));
                Ok(())
            }
            AudioLiveOutcome::Error { code, message } => {
                self.worker.answer(
                    queued.id,
                    LiveCommandState::Rejected {
                        code,
                        message: message.clone(),
                    },
                );
                if code == AudioLiveErrorCode::Unauthorized {
                    return Err(self.refuse(message));
                }
                Ok(())
            }
            AudioLiveOutcome::Snapshot { .. } => {
                let reason = "The service answered an edit with an inspection.".to_owned();
                self.worker.answer(
                    queued.id,
                    LiveCommandState::Lost {
                        reason: reason.clone(),
                    },
                );
                Err(Ended::Lost(reason))
            }
        }
    }

    /// One request and its response.
    fn exchange(&mut self, command: AudioLiveCommand) -> Result<AudioLiveResponse, Ended> {
        self.worker.next_request += 1;
        let id = self.worker.next_request;
        let body = serde_json::to_vec(&AudioLiveRequest {
            id,
            token: self.token.clone(),
            command,
        })
        .map_err(|error| Ended::Lost(error.to_string()))?;
        let mut wire = Wire::new(self);
        wire.write(&(body.len() as u32).to_le_bytes())?;
        wire.write(&body)?;
        let mut header = [0; 4];
        wire.read(&mut header)?;
        let length = u32::from_le_bytes(header) as usize;
        if length > MAX_RESPONSE_BYTES {
            return Err(Ended::Lost(format!(
                "The service sent a response of {length} bytes."
            )));
        }
        let mut payload = vec![0; length];
        wire.read(&mut payload)?;
        let stalled = wire.stalled;
        let response: AudioLiveResponse = serde_json::from_slice(&payload)
            .map_err(|error| Ended::Lost(format!("The service sent nonsense: {error}")))?;
        if response.id != id {
            return Err(Ended::Lost(format!(
                "The service answered request {} when {id} was asked.",
                response.id
            )));
        }
        if stalled {
            self.worker.status(LiveStatus::Connected {
                runtime: self.runtime,
            });
        }
        Ok(response)
    }
}

/// One exchange's socket work, which watches for the peer going quiet.
struct Wire<'a, 'b> {
    connection: &'a mut Connection<'b>,
    last_progress: Instant,
    stalled: bool,
}

impl<'a, 'b> Wire<'a, 'b> {
    fn new(connection: &'a mut Connection<'b>) -> Self {
        Self {
            connection,
            last_progress: Instant::now(),
            stalled: false,
        }
    }

    fn write(&mut self, mut bytes: &[u8]) -> Result<(), Ended> {
        while !bytes.is_empty() {
            match self.connection.stream.write(bytes) {
                Ok(0) => return Err(closed()),
                Ok(written) => {
                    bytes = &bytes[written..];
                    self.progress();
                }
                Err(error) => self.quiet(error)?,
            }
        }
        Ok(())
    }

    fn read(&mut self, mut bytes: &mut [u8]) -> Result<(), Ended> {
        while !bytes.is_empty() {
            match self.connection.stream.read(bytes) {
                Ok(0) => return Err(closed()),
                Ok(read) => {
                    bytes = &mut bytes[read..];
                    self.progress();
                }
                Err(error) => self.quiet(error)?,
            }
        }
        Ok(())
    }

    fn progress(&mut self) {
        self.last_progress = Instant::now();
    }

    /// A tick went by with no bytes, or the socket failed.
    fn quiet(&mut self, error: io::Error) -> Result<(), Ended> {
        if !matches!(
            error.kind(),
            io::ErrorKind::WouldBlock | io::ErrorKind::TimedOut | io::ErrorKind::Interrupted
        ) {
            return Err(Ended::Lost(error.to_string()));
        }
        let worker = &self.connection.worker;
        if worker.stopped() {
            return Err(Ended::Stopped);
        }
        let silent = self.last_progress.elapsed();
        if silent >= worker.options.give_up_after {
            return Err(Ended::Lost(format!(
                "The game's audio did not answer for {} seconds.",
                silent.as_secs()
            )));
        }
        if !self.stalled && silent >= worker.options.stall_after {
            self.stalled = true;
            worker.status(LiveStatus::Stalled {
                runtime: self.connection.runtime,
            });
        }
        Ok(())
    }
}

fn closed() -> Ended {
    Ended::Lost("The game's audio closed the connection.".to_owned())
}
