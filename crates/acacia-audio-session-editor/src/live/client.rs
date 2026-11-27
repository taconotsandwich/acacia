//! A connection to one audio live-update service, for anything in the editor
//! that wants to watch or change the running game's audio. All socket work
//! happens on the client's own thread, so nothing here waits on the game: a
//! game that has stopped answering costs the caller nothing but a status.
//!
//! Call [`LiveClient::update`] once a frame, then read what it brought.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use acacia_audio::{AudioInspection, AudioLiveEdit, AudioLiveEditResult, AudioLiveErrorCode};

use super::endpoint::LiveEndpoint;
use super::socket::{QueuedEdit, Source, Worker};

/// Inspections never come closer together than this, whatever is asked for.
pub const MIN_INSPECT_EVERY: Duration = Duration::from_millis(20);
/// Edits with no answer yet, past which [`LiveClient::send`] refuses.
const MAX_UNANSWERED: usize = 32;
/// Answered commands still kept for [`LiveClient::command`].
const MAX_ANSWERED: usize = 256;

/// The timing of one client.
#[derive(Clone, Debug)]
pub struct LiveOptions {
    /// The time between inspections, at least [`MIN_INSPECT_EVERY`].
    pub inspect_every: Duration,
    /// How long a request goes unanswered before [`LiveStatus::Stalled`].
    pub stall_after: Duration,
    /// How long before the connection is given up on and made again. A paused
    /// game answers nothing, and the service closes idle clients when it comes
    /// back, so this is not an error.
    pub give_up_after: Duration,
    /// The time between attempts to find the service and connect to it.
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
    /// `reason` says why the last attempt ended, if it did not just find
    /// nothing.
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
    /// The service refused the token. The client waits for a new endpoint.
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
    Observed {
        result: AudioLiveEditResult,
        sequence: u64,
    },
    /// The game said no and applied nothing.
    Rejected {
        code: AudioLiveErrorCode,
        message: String,
    },
    /// The connection went before an answer came, so the edit may or may not
    /// have applied. It is not sent again.
    Lost { reason: String },
}

impl LiveCommandState {
    fn is_pending(&self) -> bool {
        matches!(self, Self::Pending)
    }
}

/// What the socket thread has for the next [`LiveClient::update`].
#[derive(Default)]
pub(super) struct Published {
    pub(super) status: Option<LiveStatus>,
    pub(super) observation: Option<Arc<LiveObservation>>,
    pub(super) commands: Vec<(LiveCommandId, LiveCommandState)>,
}

/// Held only long enough to swap values, on either side.
#[derive(Default)]
pub(super) struct Mailbox(Mutex<Published>);

impl Mailbox {
    pub(super) fn with(&self, write: impl FnOnce(&mut Published)) {
        write(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner));
    }

    fn take(&self) -> Published {
        std::mem::take(&mut self.0.lock().unwrap_or_else(PoisonError::into_inner))
    }
}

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
    /// Follow whatever service `project_root` publishes, through restarts.
    pub fn follow_project(
        project_root: impl Into<PathBuf>,
        options: LiveOptions,
    ) -> Result<Self, String> {
        Self::start(Source::Project(project_root.into()), options)
    }

    /// Talk to one service, wherever it is.
    pub fn connect(endpoint: LiveEndpoint, options: LiveOptions) -> Result<Self, String> {
        Self::start(Source::Fixed(endpoint), options)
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

    /// Take in what the socket thread has heard. Never waits on the game.
    pub fn update(&mut self) {
        let published = self.mailbox.take();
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
        if self.thread.is_finished() {
            self.status = LiveStatus::Waiting {
                reason: Some("The live audio thread stopped unexpectedly.".to_owned()),
            };
        }
        self.forget_old_answers();
    }

    fn forget_old_answers(&mut self) {
        let answered = self
            .commands
            .iter()
            .filter(|(_, state)| !state.is_pending())
            .count();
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

    /// The latest inspection, or `None` before the first has come back. It
    /// stays through a lost connection, as what was last seen: check
    /// [`Self::status`] for whether it is still arriving.
    pub fn observation(&self) -> Option<&Arc<LiveObservation>> {
        self.observation.as_ref()
    }

    /// Queue an edit against the runtime of the latest observation. The game
    /// refuses it if its audio has restarted since, so an edit is only ever
    /// applied to the runtime it was made from.
    pub fn send(&mut self, edit: AudioLiveEdit) -> Result<LiveCommandId, String> {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let runtime = self
            .observation
            .as_ref()
            .ok_or_else(|| "The game's audio has not been inspected yet.".to_owned())?
            .runtime;
        let unanswered = self
            .commands
            .iter()
            .filter(|(_, state)| state.is_pending())
            .count();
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

/// Tells the thread to finish and does not wait: it closes the socket within
/// one read tick, or as soon as a connect in progress gives up.
impl Drop for LiveClient {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
    }
}
