//! A connection to one audio inspection service, for anything in the editor
//! that wants to watch or change a running game's audio. Network or transport
//! work happens on the client's own thread, so nothing here waits on the game:
//! a game that has stopped answering costs the caller nothing but a status.
//!
//! Call [`LiveClient::update`] once a frame, then read what it brought.

use std::collections::VecDeque;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use acacia_audio::{
    AUDIO_INSPECTION_DOMAIN, AudioInspection, AudioLiveEdit, AudioLiveEditResult, decode_audio_command_records,
    decode_audio_inspection_record, encode_scoped_audio_edit, is_stale_audio_runtime_error,
};
use acacia_inspection::{
    ConnectionStatus, InspectToken, InspectionReply, InspectionRequest, InspectionTransport, InspectionUnavailable,
    PendingReply, PlaySessionId, RemoteClientOptions, RemoteEndpoint, RemoteInspectionClient,
};

/// Inspections never come closer together than this, whatever is asked for.
pub const MIN_INSPECT_EVERY: Duration = Duration::from_millis(20);
/// Edits with no answer yet, past which [`LiveClient::send`] refuses.
const MAX_UNANSWERED: usize = 32;
/// Answered commands still kept for [`LiveClient::command`].
const MAX_ANSWERED: usize = 256;
const WORKER_POLL_TICK: Duration = Duration::from_millis(5);

/// The timing of one client.
#[derive(Clone, Debug)]
pub struct LiveOptions {
    /// The time between inspections, at least [`MIN_INSPECT_EVERY`].
    pub inspect_every: Duration,
    /// How long a request goes unanswered before [`LiveStatus::Stalled`].
    pub stall_after: Duration,
    /// How long before the connection is given up on and made again.
    pub give_up_after: Duration,
    /// The time between attempts to connect to the service.
    pub retry_every: Duration,
}

impl Default for LiveOptions {
    fn default() -> Self {
        Self {
            inspect_every: Duration::from_millis(100),
            stall_after: Duration::from_secs(1),
            give_up_after: Duration::from_secs(10),
            retry_every: Duration::from_millis(250),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LiveStatus {
    /// There is no service to talk to right now, and the client keeps looking.
    /// `reason` says why the last attempt ended, if it did not just find nothing.
    Waiting {
        reason: Option<String>,
    },
    Connecting,
    Connected {
        runtime: u64,
    },
    /// Connected, but the service has not answered for `stall_after`.
    Stalled {
        runtime: u64,
    },
    /// The service refused the token or protocol handshake.
    Refused {
        message: String,
    },
}

/// One inspection that came back from the game.
#[derive(Debug)]
pub struct LiveObservation {
    /// Counts up over the life of the client.
    pub sequence: u64,
    /// The audio runtime the snapshot describes. It changes when the game's
    /// audio restarts, and edits made from an older one are refused.
    pub runtime: u64,
    pub received_at: Instant,
    pub snapshot: Box<AudioInspection>,
}

/// Names one edit for as long as [`LiveClient::command`] remembers it. Never
/// reused, even by another client.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct LiveCommandId(pub(super) u64);

#[derive(Clone, Debug)]
pub enum LiveCommandState {
    /// Waiting its turn, or sent with no answer yet.
    Pending,
    /// The game's audio control API took the edit. That is not yet the state
    /// of the game: the render thread has still to apply it.
    Accepted { result: AudioLiveEditResult },
    /// Accepted, and an inspection requested since has come back. Its
    /// observation, from `sequence` on, is the first that can show the edit.
    Observed { result: AudioLiveEditResult, sequence: u64 },
    /// The game said no and applied nothing.
    Rejected { stale_runtime: bool, message: String },
    /// The connection went before an answer came, so the edit may or may not
    /// have applied. It is not sent again.
    Lost { reason: String },
}

impl LiveCommandState {
    pub fn is_pending(&self) -> bool {
        matches!(self, Self::Pending)
    }
}

struct QueuedEdit {
    id: LiveCommandId,
    runtime: u64,
    edit: AudioLiveEdit,
}

#[derive(Default)]
struct Published {
    status: Option<LiveStatus>,
    observation: Option<Arc<LiveObservation>>,
    commands: Vec<(LiveCommandId, LiveCommandState)>,
}

type Mailbox = crate::Mailbox<Published>;

pub struct LiveClient {
    edits: Sender<QueuedEdit>,
    mailbox: Arc<Mailbox>,
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
    status: LiveStatus,
    observation: Option<Arc<LiveObservation>>,
    commands: VecDeque<(LiveCommandId, LiveCommandState)>,
}

impl LiveClient {
    /// Connect to a remote inspection endpoint over TCP or WebSocket.
    pub fn connect(endpoint: RemoteEndpoint, token: InspectToken, options: LiveOptions) -> Result<Self, String> {
        Self::start(Source::Remote(endpoint, token), options)
    }

    /// Drive a caller-supplied [`InspectionTransport`] on a background worker thread.
    pub fn from_transport(
        transport: Box<dyn InspectionTransport + Send>,
        options: LiveOptions,
    ) -> Result<Self, String> {
        Self::start(Source::Transport(transport), options)
    }

    fn start(source: Source, options: LiveOptions) -> Result<Self, String> {
        let (edits, edit_rx) = mpsc::channel();
        let mailbox = Arc::new(Mailbox::default());
        let stop = Arc::new(AtomicBool::new(false));
        let worker = Worker::new(source, options, edit_rx, mailbox.clone(), stop.clone());
        let thread = thread::Builder::new()
            .name("acacia-audio-live".to_owned())
            .spawn(move || worker.run())
            .map_err(|error| format!("Could not start the live audio thread: {error}"))?;
        Ok(Self {
            edits,
            mailbox,
            stop,
            thread,
            status: LiveStatus::Connecting,
            observation: None,
            commands: VecDeque::new(),
        })
    }

    /// Take in what the worker thread has heard. Never waits on the game.
    pub fn update(&mut self) {
        let published = self.mailbox.take_default();
        if let Some(status) = published.status {
            self.status = status;
        }
        if let Some(observation) = published.observation {
            self.observation = Some(observation);
        }
        for (id, state) in published.commands {
            if let Some((_, slot)) = self.commands.iter_mut().find(|(known, _)| *known == id) {
                *slot = state;
            }
        }
        if self.thread.is_finished() && !matches!(self.status, LiveStatus::Refused { .. }) {
            self.status = LiveStatus::Waiting {
                reason: Some("The live audio thread stopped unexpectedly.".to_owned()),
            };
        }
        self.forget_old_answers();
    }

    fn forget_old_answers(&mut self) {
        let answered = self.commands.iter().filter(|(_, state)| !state.is_pending()).count();
        let mut excess = answered.saturating_sub(MAX_ANSWERED);
        self.commands.retain(|(_, state)| {
            let forget = excess > 0 && !state.is_pending();
            excess -= usize::from(forget);
            !forget
        });
    }

    pub fn status(&self) -> &LiveStatus {
        &self.status
    }

    /// The latest inspection, or `None` before the first has come back. It stays
    /// through a lost connection as what was last seen: check [`Self::status`]
    /// for whether updates are still arriving.
    pub fn observation(&self) -> Option<&Arc<LiveObservation>> {
        self.observation.as_ref()
    }

    /// Queue an edit against the runtime of the latest observation. The game
    /// refuses it if its audio has restarted since.
    pub fn send(&mut self, edit: AudioLiveEdit) -> Result<LiveCommandId, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let runtime = self
            .observation
            .as_ref()
            .ok_or_else(|| "The game's audio has not been inspected yet.".to_owned())?
            .runtime;
        let unanswered = self.commands.iter().filter(|(_, state)| state.is_pending()).count();
        if unanswered >= MAX_UNANSWERED {
            return Err("The game is not answering fast enough to take more edits.".to_owned());
        }
        let id = LiveCommandId(NEXT.fetch_add(1, Ordering::Relaxed));
        self.edits
            .send(QueuedEdit { id, runtime, edit })
            .map_err(|_| "The live audio thread has stopped.".to_owned())?;
        self.commands.push_back((id, LiveCommandState::Pending));
        Ok(id)
    }

    /// Where an edit has got to, or `None` once it is too old to remember.
    pub fn command(&self, id: LiveCommandId) -> Option<&LiveCommandState> {
        self.commands
            .iter()
            .find(|(known, _)| *known == id)
            .map(|(_, state)| state)
    }
}

/// Signals the worker thread to finish immediately without blocking the caller.
impl Drop for LiveClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}

enum Source {
    Remote(RemoteEndpoint, InspectToken),
    Transport(Box<dyn InspectionTransport + Send>),
}

enum InFlight {
    Capture {
        started: Instant,
        accepted_before_send: Vec<(LiveCommandId, AudioLiveEditResult)>,
        pending: PendingReply,
    },
    Command {
        id: LiveCommandId,
        started: Instant,
        pending: PendingReply,
    },
}

struct Worker {
    source: Source,
    options: LiveOptions,
    edit_rx: Receiver<QueuedEdit>,
    mailbox: Arc<Mailbox>,
    stop: Arc<AtomicBool>,
    queued_edits: VecDeque<QueuedEdit>,
    accepted_waiting_capture: Vec<(LiveCommandId, AudioLiveEditResult)>,
    sequence: u64,
    latest_runtime: u64,
    last_capture_at: Option<Instant>,
    seen_wait_status: bool,
    last_reported_status: Option<LiveStatus>,
}

impl Worker {
    fn new(
        source: Source,
        options: LiveOptions,
        edit_rx: Receiver<QueuedEdit>,
        mailbox: Arc<Mailbox>,
        stop: Arc<AtomicBool>,
    ) -> Self {
        Self {
            source,
            options,
            edit_rx,
            mailbox,
            stop,
            queued_edits: VecDeque::new(),
            accepted_waiting_capture: Vec::new(),
            sequence: 0,
            latest_runtime: 0,
            last_capture_at: None,
            seen_wait_status: false,
            last_reported_status: None,
        }
    }

    fn run(mut self) {
        let source = std::mem::replace(
            &mut self.source,
            Source::Remote(
                RemoteEndpoint::WebSocket(String::new()),
                InspectToken::from_bytes([0u8; 32]),
            ),
        );
        match source {
            Source::Remote(endpoint, token) => self.run_remote(endpoint, token),
            Source::Transport(mut transport) => self.run_transport(&mut *transport),
        }
    }

    fn drain_incoming_edits(&mut self) {
        while let Ok(edit) = self.edit_rx.try_recv() {
            self.queued_edits.push_back(edit);
        }
    }

    fn publish_status(&mut self, status: LiveStatus) {
        if self.last_reported_status.as_ref() != Some(&status) {
            self.last_reported_status = Some(status.clone());
            self.mailbox.with(|slot| slot.status = Some(status));
        }
    }

    fn publish_command(&self, id: LiveCommandId, state: LiveCommandState) {
        self.mailbox.with(|slot| slot.commands.push((id, state)));
    }

    fn lose_queued_edits(&mut self, reason: &str) {
        while let Some(edit) = self.queued_edits.pop_front() {
            self.publish_command(
                edit.id,
                LiveCommandState::Lost {
                    reason: reason.to_owned(),
                },
            );
        }
    }

    fn lose_in_flight(&mut self, in_flight: InFlight, reason: &str) {
        if let InFlight::Command { id, .. } = in_flight {
            self.publish_command(
                id,
                LiveCommandState::Lost {
                    reason: reason.to_owned(),
                },
            );
        }
    }

    fn apply_capture_reply(
        &mut self,
        reply: InspectionReply,
        accepted_before_send: Vec<(LiveCommandId, AudioLiveEditResult)>,
    ) -> Result<(), String> {
        let snapshot = reply.map_err(|err| err.to_string())?;
        if snapshot.records.is_empty() {
            return Err("Audio is not enabled in this session.".to_owned());
        }
        if snapshot.records.len() != 1 {
            return Err(format!(
                "Audio inspection returned {} records instead of 1.",
                snapshot.records.len()
            ));
        }
        let (runtime, parsed) = decode_audio_inspection_record(&snapshot.records[0]).map_err(|err| err.to_string())?;
        self.latest_runtime = runtime;
        self.sequence += 1;
        let seq = self.sequence;
        let observation = Arc::new(LiveObservation {
            sequence: seq,
            runtime,
            received_at: Instant::now(),
            snapshot: Box::new(parsed),
        });
        let status = LiveStatus::Connected { runtime };
        self.last_reported_status = Some(status.clone());
        self.mailbox.with(|slot| {
            slot.observation = Some(observation);
            slot.status = Some(status);
            for (id, result) in accepted_before_send {
                slot.commands
                    .push((id, LiveCommandState::Observed { result, sequence: seq }));
            }
        });
        Ok(())
    }

    fn apply_command_reply(&mut self, id: LiveCommandId, reply: InspectionReply) {
        match reply {
            Ok(snapshot) => match decode_audio_command_records(&snapshot.records) {
                Ok((_, _, result)) => {
                    self.accepted_waiting_capture.push((id, result.clone()));
                    self.publish_command(id, LiveCommandState::Accepted { result });
                }
                Err(error) => {
                    self.publish_command(
                        id,
                        LiveCommandState::Rejected {
                            stale_runtime: false,
                            message: error.to_string(),
                        },
                    );
                }
            },
            Err(InspectionUnavailable::ProviderFailed { detail, .. }) => {
                self.publish_command(
                    id,
                    LiveCommandState::Rejected {
                        stale_runtime: is_stale_audio_runtime_error(&detail),
                        message: detail,
                    },
                );
            }
            Err(other) => {
                self.publish_command(
                    id,
                    LiveCommandState::Lost {
                        reason: other.to_string(),
                    },
                );
            }
        }
    }

    fn run_remote(&mut self, endpoint: RemoteEndpoint, token: InspectToken) {
        let client_opts = RemoteClientOptions {
            connect_timeout: self.options.give_up_after,
            request_timeout: self.options.give_up_after,
            stall_timeout: self.options.stall_after,
            reconnect_interval: Some(self.options.retry_every),
            ..RemoteClientOptions::default()
        };
        let mut remote = Some(RemoteInspectionClient::connect_with_options(
            endpoint.clone(),
            token.clone(),
            client_opts.clone(),
        ));
        let mut in_flight: Option<InFlight> = None;
        let mut active_session: Option<PlaySessionId> = None;
        let mut reset_until: Option<Instant> = None;

        while !self.stop.load(Ordering::Acquire) {
            self.drain_incoming_edits();

            if let Some(until) = reset_until {
                self.lose_queued_edits("Reconnecting after an invalid inspection response.");
                if Instant::now() < until {
                    thread::sleep(WORKER_POLL_TICK);
                    continue;
                }
                reset_until = None;
                remote = Some(RemoteInspectionClient::connect_with_options(
                    endpoint.clone(),
                    token.clone(),
                    client_opts.clone(),
                ));
            }

            let Some(client) = remote.as_ref() else {
                break;
            };

            if client.is_auth_refused() {
                let message = client
                    .last_error()
                    .unwrap_or_else(|| "Remote inspection token was refused.".to_owned());
                if let Some(flight) = in_flight.take() {
                    self.lose_in_flight(flight, &message);
                }
                self.lose_queued_edits(&message);
                self.publish_status(LiveStatus::Refused { message });
                return;
            }

            let status = client.status();
            let err_reason = client.last_error();

            if let Some(flight) = in_flight.take() {
                match self.poll_remote_flight(flight) {
                    FlightPoll::Pending(same) => {
                        in_flight = Some(same);
                    }
                    FlightPoll::BadPayload(reason) => {
                        self.seen_wait_status = true;
                        self.publish_status(LiveStatus::Waiting {
                            reason: Some(reason.clone()),
                        });
                        self.lose_queued_edits(&reason);
                        remote = None;
                        reset_until = Some(Instant::now() + self.options.retry_every);
                        thread::sleep(WORKER_POLL_TICK);
                        continue;
                    }
                    FlightPoll::Unavailable(reason) => {
                        self.seen_wait_status = true;
                        self.publish_status(LiveStatus::Waiting { reason: Some(reason) });
                        self.last_capture_at = Some(Instant::now());
                    }
                    FlightPoll::Done => {}
                }
            }

            match status {
                ConnectionStatus::Connecting => {
                    active_session = None;
                    if let Some(flight) = in_flight.take() {
                        self.lose_in_flight(flight, "The connection was lost.");
                    }
                    self.lose_queued_edits("No active connection to the game.");
                    if !self.seen_wait_status {
                        self.publish_status(LiveStatus::Connecting);
                    }
                }
                ConnectionStatus::Disconnected | ConnectionStatus::Refused => {
                    active_session = None;
                    let reason = err_reason.unwrap_or_else(|| "The connection to the game ended.".to_owned());
                    if let Some(flight) = in_flight.take() {
                        self.lose_in_flight(flight, &reason);
                    }
                    self.lose_queued_edits(&reason);
                    self.seen_wait_status = true;
                    self.publish_status(LiveStatus::Waiting { reason: Some(reason) });
                }
                ConnectionStatus::Stalled => {
                    self.publish_status(LiveStatus::Stalled {
                        runtime: self.latest_runtime,
                    });
                }
                ConnectionStatus::Connected => {
                    let Some(session) = client.session() else {
                        thread::sleep(WORKER_POLL_TICK);
                        continue;
                    };
                    if active_session != Some(session) {
                        active_session = Some(session);
                        self.seen_wait_status = false;
                        self.last_capture_at = None;
                        if let Some(flight) = in_flight.take() {
                            self.lose_in_flight(flight, "The remote session changed.");
                        }
                    }

                    if in_flight.is_none() {
                        in_flight = self.start_next_remote_flight(client, session);
                    }
                }
            }

            thread::sleep(WORKER_POLL_TICK);
        }
    }

    fn poll_remote_flight(&mut self, flight: InFlight) -> FlightPoll {
        match flight {
            InFlight::Command { id, started, pending } => match pending.try_recv() {
                Ok(Some(reply)) => {
                    self.apply_command_reply(id, reply);
                    FlightPoll::Done
                }
                Err(unavailable) => {
                    self.publish_command(
                        id,
                        LiveCommandState::Lost {
                            reason: unavailable.to_string(),
                        },
                    );
                    FlightPoll::Done
                }
                Ok(None) => {
                    if started.elapsed() >= self.options.stall_after {
                        self.publish_status(LiveStatus::Stalled {
                            runtime: self.latest_runtime,
                        });
                    }
                    FlightPoll::Pending(InFlight::Command { id, started, pending })
                }
            },
            InFlight::Capture {
                started,
                accepted_before_send,
                pending,
            } => match pending.try_recv() {
                Ok(Some(Ok(snapshot))) => match self.apply_capture_reply(Ok(snapshot), accepted_before_send) {
                    Ok(()) => FlightPoll::Done,
                    Err(reason) => FlightPoll::BadPayload(reason),
                },
                Ok(Some(Err(unavailable))) => {
                    self.accepted_waiting_capture.extend(accepted_before_send);
                    FlightPoll::Unavailable(unavailable.to_string())
                }
                Err(unavailable) => {
                    self.accepted_waiting_capture.extend(accepted_before_send);
                    FlightPoll::Unavailable(unavailable.to_string())
                }
                Ok(None) => {
                    if started.elapsed() >= self.options.stall_after {
                        self.publish_status(LiveStatus::Stalled {
                            runtime: self.latest_runtime,
                        });
                    }
                    FlightPoll::Pending(InFlight::Capture {
                        started,
                        accepted_before_send,
                        pending,
                    })
                }
            },
        }
    }

    fn start_next_remote_flight(
        &mut self,
        client: &RemoteInspectionClient,
        session: PlaySessionId,
    ) -> Option<InFlight> {
        while let Some(edit) = self.queued_edits.pop_front() {
            let query = match encode_scoped_audio_edit(edit.runtime, &edit.edit) {
                Ok(bytes) => bytes,
                Err(error) => {
                    self.publish_command(
                        edit.id,
                        LiveCommandState::Rejected {
                            stale_runtime: false,
                            message: error.to_string(),
                        },
                    );
                    continue;
                }
            };
            let request = InspectionRequest {
                session,
                domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                query,
            };
            match client.try_command(request) {
                Ok(pending) => {
                    return Some(InFlight::Command {
                        id: edit.id,
                        started: Instant::now(),
                        pending,
                    });
                }
                Err(unavailable) => {
                    self.publish_command(
                        edit.id,
                        LiveCommandState::Lost {
                            reason: unavailable.to_string(),
                        },
                    );
                    return None;
                }
            }
        }

        let interval = self.options.inspect_every.max(MIN_INSPECT_EVERY);
        let due = self.last_capture_at.is_none_or(|last| last.elapsed() >= interval);
        if !due {
            return None;
        }
        self.last_capture_at = Some(Instant::now());
        let accepted_before_send = std::mem::take(&mut self.accepted_waiting_capture);
        let request = InspectionRequest {
            session,
            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
            query: Vec::new(),
        };
        match client.try_capture(request) {
            Ok(pending) => Some(InFlight::Capture {
                started: Instant::now(),
                accepted_before_send,
                pending,
            }),
            Err(unavailable) => {
                self.accepted_waiting_capture.extend(accepted_before_send);
                self.publish_status(LiveStatus::Waiting {
                    reason: Some(unavailable.to_string()),
                });
                None
            }
        }
    }

    fn run_transport(&mut self, transport: &mut dyn InspectionTransport) {
        let mut active_session: Option<PlaySessionId> = None;
        while !self.stop.load(Ordering::Acquire) {
            self.drain_incoming_edits();
            let Some(session) = transport.session() else {
                active_session = None;
                self.lose_queued_edits("No active Play inspection session.");
                self.publish_status(LiveStatus::Waiting { reason: None });
                thread::sleep(self.options.retry_every.min(WORKER_POLL_TICK * 4));
                continue;
            };
            if active_session != Some(session) {
                active_session = Some(session);
                self.last_capture_at = None;
            }
            if let Some(edit) = self.queued_edits.pop_front() {
                match encode_scoped_audio_edit(edit.runtime, &edit.edit) {
                    Ok(query) => {
                        let reply = transport.command(InspectionRequest {
                            session,
                            domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                            query,
                        });
                        self.apply_command_reply(edit.id, reply);
                    }
                    Err(error) => {
                        self.publish_command(
                            edit.id,
                            LiveCommandState::Rejected {
                                stale_runtime: false,
                                message: error.to_string(),
                            },
                        );
                    }
                }
                continue;
            }
            let interval = self.options.inspect_every.max(MIN_INSPECT_EVERY);
            if self.last_capture_at.is_none_or(|last| last.elapsed() >= interval) {
                self.last_capture_at = Some(Instant::now());
                let accepted_before_send = std::mem::take(&mut self.accepted_waiting_capture);
                let reply = transport.capture(InspectionRequest {
                    session,
                    domain: AUDIO_INSPECTION_DOMAIN.to_owned(),
                    query: Vec::new(),
                });
                if let Err(err) = self.apply_capture_reply(reply, accepted_before_send) {
                    self.publish_status(LiveStatus::Waiting { reason: Some(err) });
                }
            }
            thread::sleep(WORKER_POLL_TICK);
        }
    }
}

enum FlightPoll {
    Pending(InFlight),
    Done,
    Unavailable(String),
    BadPayload(String),
}
