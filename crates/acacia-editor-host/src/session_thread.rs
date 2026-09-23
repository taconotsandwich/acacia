//! Running the editor session on a thread of its own, reached through a `Send`
//! handle.
//!
//! [`SessionThread`] spawns one thread, obtains the session from a `Send`
//! constructor, and owns every mutation and the final drop. [`EditorSession`]
//! is `Send`, so the constructor can either build a fresh session there or move
//! an existing session with its installed IPC play backend across the boundary.
//!
//! What callers hold instead is [`SessionHandle`]: `Send + Sync + Clone`, made
//! of a [`SnapshotQueryRouter`] and one channel. A `Query` route is answered
//! from the published snapshot on the calling thread and never becomes a
//! message at all; every mutating route is one message with a private reply
//! channel, and the reply is a [`SessionReply`] carrying the response together
//! with the typed refresh hints the host repaints from. One message type covers
//! all mutating routes, because the route table already knows how to
//! dispatch itself once it has the session. A driver that needs the session for
//! a whole compound operation rather than a single route -- replaying a session
//! log is the one this crate has -- sends that operation as one such message
//! through [`SessionHandle::with_session`].
//!
//! Ordering falls out of that shape: the session publishes its snapshot inside
//! [`EditorHost::dispatch`], before the reply is sent, so a query issued after a
//! command's reply necessarily observes that command.
//!
//! A panic inside a route takes the session thread down. That is deliberate: a
//! session that unwound mid-command has no defined state left to serve. The
//! caller that was waiting gets an error reply instead of a hang, every later
//! caller gets the same error instead of silence, and joining reports
//! [`SessionThreadError::Panicked`]. Queries keep answering from the last
//! snapshot the session published, which outlives the thread.

use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::JoinHandle;

use acacia_editor::protocol::refresh_hints;
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor::state::{PublishedSnapshot, SnapshotHandle};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

use crate::editor_services::EditorServices;
use crate::snapshot_queries::SnapshotQueryRouter;

mod state;
use state::SessionState;
mod frame;
pub use frame::SessionFrame;
#[cfg(feature = "editor-package-acacia-graph")]
mod graph;
#[cfg(feature = "editor-package-acacia-graph")]
pub use graph::{GraphFrame, GraphNodePreview};
mod control;
mod thumbnails;
pub use thumbnails::AssetThumbnail;

/// The message a mutating route answers with once the session thread is gone,
/// whether it stopped on request or a route panicked and took it down.
pub const SESSION_THREAD_CLOSED: &str = "The editor session thread is no longer running.";

/// The OS thread name the session runs under, so a stack trace or a profiler
/// names it.
const SESSION_THREAD_NAME: &str = "acacia-editor-session";

#[derive(Debug, thiserror::Error)]
pub enum SessionThreadError {
    #[error("the editor session thread could not be started: {0}")]
    Spawn(#[from] std::io::Error),
    #[error("the editor session thread panicked while constructing the session")]
    Construction,
    #[error("the editor services could not be initialized: {0}")]
    Initialization(String),
    #[error("the editor session thread panicked")]
    Panicked,
}

/// One route's answer from the session thread.
///
/// The response is what the caller asked for; the hints are what the host has
/// to repaint because of it. They ride together because the host needs both
/// after every command and has no other way back to the session.
#[derive(Clone, Debug, PartialEq)]
pub struct SessionReply {
    pub response: EditorHostResponse,
    pub hints: Vec<EditorRefreshHint>,
}

impl SessionReply {
    fn new(response: EditorHostResponse) -> Self {
        Self {
            hints: refresh_hints(&response),
            response,
        }
    }
}

enum SessionMessage {
    Run(
        Box<dyn FnOnce(&mut SessionState) -> EditorHostResponse + Send>,
        Sender<SessionReply>,
    ),
    Stop,
}

/// A cloneable, thread-safe way to reach one editor session.
///
/// Cheap to clone: a snapshot handle (`Arc`), a stateless [`EditorHost`], and a
/// shared sender. Every clone reaches the same session.
#[derive(Clone, Debug)]
pub struct SessionHandle {
    queries: SnapshotQueryRouter,
    commands: Arc<Mutex<Sender<SessionMessage>>>,
    #[cfg(feature = "test-support")]
    command_observers: Arc<Mutex<Vec<Sender<acacia_editor::session::EditorCommandResult>>>>,
}

impl acacia_core::Resource for SessionHandle {}

impl SessionHandle {
    /// Answer `request`.
    ///
    /// A `Query` route is served here, from the published snapshot, and never
    /// reaches the session thread -- so a query answers even while the session
    /// is busy with a long command, and even after the thread has stopped.
    /// Everything else becomes one message and blocks for its reply.
    pub fn dispatch(&self, request: EditorHostRequest) -> EditorHostResponse {
        self.dispatch_reply(request).response
    }

    /// [`Self::dispatch`], keeping the refresh hints the answer carries.
    pub fn dispatch_reply(&self, request: EditorHostRequest) -> SessionReply {
        match self.queries.dispatch(&request) {
            Some(response) => SessionReply::new(response),
            None => self.run_state(move |state| state.dispatch(request)),
        }
    }

    /// Run `job` against the session on its thread and bring its value back.
    ///
    /// [`Self::dispatch`] answers one request; this answers one *operation*. A
    /// driver that has to hold the session across several steps -- replaying a
    /// session log, for one -- sends the whole operation as a single job, so
    /// nothing interleaves with it and the session still never leaves its
    /// thread. `None` means the session thread is no longer running, whether it
    /// was stopped or `job` panicked and took it down.
    pub fn with_session<T, F>(&self, job: F) -> Option<T>
    where
        F: FnOnce(&mut EditorSession) -> T + Send + 'static,
        T: Send + 'static,
    {
        let (produced, values) = mpsc::channel();
        self.run(move |session| {
            let value = job(session);
            session.publish_snapshot();
            let _ = produced.send(value);
            EditorHostResponse::success(None)
        });
        // `run` returns only after the job has sent, so nothing waiting here
        // means the job never ran at all.
        values.try_recv().ok()
    }

    /// Apply an authoring command and its renderer refresh before publishing it.
    pub fn command<F>(&self, job: F) -> Option<acacia_editor::session::EditorCommandResult>
    where
        F: FnOnce(&mut EditorSession) -> acacia_editor::session::EditorCommandResult
            + Send
            + 'static,
    {
        let (produced, values) = mpsc::channel();
        self.run_state(move |state| {
            let result = state.command(job);
            let _ = produced.send(result);
            EditorHostResponse::success(None)
        });
        let result = values.try_recv().ok()?;
        #[cfg(feature = "test-support")]
        self.command_observers
            .lock()
            .unwrap()
            .retain(|observer| observer.send(result.clone()).is_ok());
        Some(result)
    }

    #[cfg(feature = "test-support")]
    pub fn observe_commands(&self) -> Receiver<acacia_editor::session::EditorCommandResult> {
        let (sender, receiver) = mpsc::channel();
        self.command_observers.lock().unwrap().push(sender);
        receiver
    }

    /// Execute a frontend operation with services confined to their owning thread.
    pub fn with_services<T, F>(&self, job: F) -> Option<T>
    where
        F: FnOnce(&std::rc::Rc<EditorServices>) -> T + Send + 'static,
        T: Send + 'static,
    {
        let (produced, values) = mpsc::channel();
        self.run_state(move |state| {
            if let Some(services) = state.services() {
                let value = job(services);
                services.session().borrow_mut().publish_snapshot();
                let _ = produced.send(value);
            }
            EditorHostResponse::success(None)
        });
        values.try_recv().ok()
    }

    pub fn set_surface_metrics(
        &self,
        metrics: crate::render_coordinator::tick::EditorSurfaceMetrics,
    ) {
        self.run_state(move |state| {
            state.set_metrics(metrics);
            EditorHostResponse::success(None)
        });
    }

    /// Advance visible surfaces and project workers once on their owning thread.
    pub fn tick(
        &self,
        metrics: crate::render_coordinator::tick::EditorSurfaceMetrics,
    ) -> Option<SessionFrame> {
        let (produced, values) = mpsc::channel();
        self.run_state(move |state| {
            if let Some(frame) = state.tick(metrics) {
                let _ = produced.send(frame);
            }
            EditorHostResponse::success(None)
        });
        values.try_recv().ok()
    }

    /// The handle queries are answered from, for a caller that hydrates a
    /// viewport out of the snapshot or watches its version.
    pub fn snapshots(&self) -> &SnapshotHandle {
        self.queries.snapshots()
    }

    /// The current snapshot with the version it was published at.
    pub fn read(&self) -> PublishedSnapshot {
        self.queries.snapshots().read()
    }

    /// The publish version the next query will be answered from.
    pub fn version(&self) -> u64 {
        self.queries.version()
    }

    /// Run `job` against the session on its thread and wait for the reply.
    ///
    /// The one path to the session. A closed thread answers rather than hangs.
    pub(crate) fn run<F>(&self, job: F) -> SessionReply
    where
        F: FnOnce(&mut EditorSession) -> EditorHostResponse + Send + 'static,
    {
        self.run_state(move |state| state.with_session(job))
    }

    fn run_state<F>(&self, job: F) -> SessionReply
    where
        F: FnOnce(&mut SessionState) -> EditorHostResponse + Send + 'static,
    {
        let (reply, replies) = mpsc::channel();
        let queued = self
            .commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(SessionMessage::Run(Box::new(job), reply));
        if queued.is_err() {
            return Self::closed();
        }
        // An error here means the thread died holding the reply channel, which
        // is exactly the panic case: report it instead of blocking forever.
        replies.recv().unwrap_or_else(|_| Self::closed())
    }

    fn closed() -> SessionReply {
        SessionReply::new(EditorHostResponse::error(
            EditorHostErrorKind::HostFailure,
            SESSION_THREAD_CLOSED,
        ))
    }

    fn stop(&self) {
        let _ = self
            .commands
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(SessionMessage::Stop);
    }
}

/// Owns the thread the editor session lives on.
///
/// Dropping it asks the thread to finish the message it is on, drop the
/// session, and exit, then waits for that. Outstanding [`SessionHandle`] clones
/// do not hold shutdown up; they simply start answering with
/// [`SESSION_THREAD_CLOSED`].
pub struct SessionThread {
    handle: SessionHandle,
    thread: Option<JoinHandle<()>>,
}

impl acacia_core::Resource for SessionThread {}

impl SessionThread {
    /// Spawn the session thread and wait until `constructor` has built the
    /// session on it.
    ///
    /// `constructor` can build a fresh session or move an existing one onto
    /// the session thread.
    pub fn spawn<F>(constructor: F) -> Result<Self, SessionThreadError>
    where
        F: FnOnce() -> EditorSession + Send + 'static,
    {
        Self::spawn_state(move || Ok(SessionState::Session(constructor())))
    }

    /// Construct and drop all frontend-neutral services on the same thread.
    pub fn spawn_services<F>(constructor: F) -> Result<Self, SessionThreadError>
    where
        F: FnOnce() -> Result<EditorServices, String> + Send + 'static,
    {
        Self::spawn_state(move || constructor().map(SessionState::live))
    }

    fn spawn_state<F>(constructor: F) -> Result<Self, SessionThreadError>
    where
        F: FnOnce() -> Result<SessionState, String> + Send + 'static,
    {
        let (commands, messages) = mpsc::channel();
        let (ready, started) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name(SESSION_THREAD_NAME.to_string())
            .spawn(move || serve(constructor, ready, messages))?;
        let Ok(snapshots) = started.recv() else {
            // The only way the handshake fails is an unwind in `constructor`.
            let _ = thread.join();
            return Err(SessionThreadError::Construction);
        };
        let snapshots = match snapshots {
            Ok(snapshots) => snapshots,
            Err(error) => {
                let _ = thread.join();
                return Err(SessionThreadError::Initialization(error));
            }
        };
        Ok(Self {
            handle: SessionHandle {
                queries: SnapshotQueryRouter::new(snapshots),
                commands: Arc::new(Mutex::new(commands)),
                #[cfg(feature = "test-support")]
                command_observers: Default::default(),
            },
            thread: Some(thread),
        })
    }

    /// A handle on the session. Hand these out freely; they are all equal.
    pub fn handle(&self) -> SessionHandle {
        self.handle.clone()
    }

    /// Stop the thread and wait for it to drop the session.
    pub fn stop(mut self) -> Result<(), SessionThreadError> {
        self.shutdown()
    }

    fn shutdown(&mut self) -> Result<(), SessionThreadError> {
        let Some(thread) = self.thread.take() else {
            return Ok(());
        };
        self.handle.stop();
        thread.join().map_err(|_| SessionThreadError::Panicked)
    }
}

impl Drop for SessionThread {
    fn drop(&mut self) {
        let _ = self.shutdown();
    }
}

/// The session thread's whole life: build the session, publish the handle the
/// spawner waits on, serve messages, drop the session here.
fn serve<F>(
    constructor: F,
    ready: Sender<Result<SnapshotHandle, String>>,
    messages: Receiver<SessionMessage>,
) where
    F: FnOnce() -> Result<SessionState, String>,
{
    let mut session = match constructor() {
        Ok(session) => session,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    if ready
        .send(Ok(session.with_session(|session| session.snapshot_handle())))
        .is_err()
    {
        return;
    }
    while let Ok(message) = messages.recv() {
        let SessionMessage::Run(job, reply) = message else {
            break;
        };
        // A dropped reply channel means the caller gave up; the session keeps
        // the effect either way, exactly as an in-thread dispatch would.
        let _managed_host = session.managed_scope();
        let _ = reply.send(SessionReply::new(job(&mut session)));
    }
    // Explicit, because it is the point: the session is destroyed on the thread
    // that built it.
    drop(session);
}

#[cfg(test)]
#[path = "tests/session_thread/mod.rs"]
mod tests;
