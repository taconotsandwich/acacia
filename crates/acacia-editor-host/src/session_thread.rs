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
//! A frontend that draws only when something changes hands the thread an
//! interval and a waker through [`SessionHandle::run_frames`]. From then on the
//! thread also advances the visible surfaces and background work on its own,
//! between messages: a tick while the session has work, no more often than
//! once per interval. A tick follows each served message and each wake, and
//! each tick says when the session next has work of its own: at once while
//! something is under way, at a time when only a timer runs. A session at
//! rest blocks on its inbox. What becomes ready for it on another thread --
//! a log entry, a settled file change, thumbnails the frontend named -- wakes
//! it through the inbox, as one message until the thread takes it. Whenever a
//! tick or a message changes something the panels show -- the snapshot, the
//! dock, or the state a tick reports -- the thread raises
//! [`SessionHandle::revision`] and wakes the frontend; a tick that only made
//! surface images just wakes it. What a tick made waits in
//! [`SessionHandle::take_frame`]. Ticks that change nothing wake nobody.
//! After a tick the thread also makes the asset thumbnails the frontend named
//! in [`SessionHandle::thumbnails`], which answers without waiting for it.
//!
//! A panic inside a route takes the session thread down. That is deliberate: a
//! session that unwound mid-command has no defined state left to serve. The
//! caller that was waiting gets an error reply instead of a hang, every later
//! caller gets the same error instead of silence, and joining reports
//! [`SessionThreadError::Panicked`]. Queries keep answering from the last
//! snapshot the session published, which outlives the thread.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::task::{Wake, Waker};
use std::thread::JoinHandle;
use std::time::Duration;

use acacia_editor::protocol::refresh_hints;
use acacia_editor::session::{EditorRefreshHint, EditorSession};
use acacia_editor::state::{PublishedSnapshot, SnapshotHandle};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse};

use crate::editor_services::EditorServices;
use crate::snapshot_queries::SnapshotQueryRouter;

#[cfg(any(test, feature = "benchmarks"))]
pub mod workload;

mod state;
use state::SessionState;
mod feed;
use feed::{Pump, SessionFeed};
mod frame;
pub use frame::{AssetPreviewPicture, SessionFrame};
#[cfg(unix)]
mod control;
mod presentation;
pub use presentation::{EditorOverlayCanvases, EditorSettingsPageCanvas, EditorWindowCanvases, OverlayCanvasMap};
mod key_labels;
mod services;
mod submit;
mod thumbnails;
pub use thumbnails::{AssetThumbnails, WantedThumbnails};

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
    Initialization(#[source] Box<dyn std::error::Error + Send + Sync>),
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
    /// A job nobody waits for. What it leaves is in the feed, and the
    /// frontend is woken once it ran.
    Submit(Box<dyn FnOnce(&mut SessionState) + Send>),
    Frames(Duration, Waker),
    /// Something became ready for the session on another thread.
    Wake,
    Stop,
}

/// The one channel into the session thread, which every handle shares. It is
/// also the thread's waker: what becomes ready for the session on another
/// thread reaches it as a message, like everything else.
#[derive(Debug)]
struct Inbox {
    messages: Mutex<Sender<SessionMessage>>,
    /// Whether a [`SessionMessage::Wake`] the thread has not taken waits in
    /// the channel.
    woken: AtomicBool,
}

impl Inbox {
    fn new(messages: Sender<SessionMessage>) -> Self {
        Self {
            messages: Mutex::new(messages),
            woken: AtomicBool::new(false),
        }
    }

    /// Queue `message` for the session thread. It comes back once the thread
    /// is gone.
    fn send(&self, message: SessionMessage) -> Result<(), mpsc::SendError<SessionMessage>> {
        self.messages
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .send(message)
    }

    /// Have the session thread tick for what became ready for it. One wake
    /// stands for all that is ready until the thread takes it, so a source
    /// that wakes often costs the thread one message.
    fn rouse(&self) {
        if !self.woken.swap(true, Ordering::SeqCst) {
            let _ = self.send(SessionMessage::Wake);
        }
    }

    /// The thread took the wake. It ticks for it from here on, so what
    /// becomes ready after this wakes it again.
    fn taken(&self) {
        self.woken.swap(false, Ordering::SeqCst);
    }
}

impl Wake for Inbox {
    fn wake(self: Arc<Self>) {
        self.rouse();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.rouse();
    }
}

/// A cloneable, thread-safe way to reach one editor session.
///
/// Cheap to clone: a snapshot handle (`Arc`), a stateless [`EditorHost`], a
/// shared sender, and the shared feed. Every clone reaches the same session.
#[derive(Clone, Debug)]
pub struct SessionHandle {
    queries: SnapshotQueryRouter,
    /// Where a session with services shows its invocations to any thread.
    board: Option<Arc<crate::agentic::Board>>,
    inbox: Arc<Inbox>,
    feed: Arc<SessionFeed>,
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
        if let Some(response) = self.answer_off_thread(&request) {
            return SessionReply::new(response);
        }
        let needs_live_services = self.board.is_some()
            && request.api == acacia_editor_protocol::routes::api::EDITOR_SESSION_ASSETS_GET_PREVIEW;
        if !needs_live_services && let Some(response) = self.queries.dispatch(&request) {
            return SessionReply::new(response);
        }
        self.run_state(move |state| state.dispatch(request))
    }

    /// How long this session has gone with no request over its control socket
    /// and no work under way. `None` for a session with no invocations to serve.
    pub fn idle_for(&self) -> Option<Duration> {
        Some(self.board.as_ref()?.idle_for(&self.read().snapshot))
    }

    /// Block the calling thread until this headless session has been asked to
    /// close and settled its unfinished runs, the session thread has stopped,
    /// or `idle_timeout` has elapsed with no client request and no active work.
    pub fn wait_until_stopped(&self, idle_timeout: Option<Duration>) {
        struct UnparkThread(std::thread::Thread);
        impl Wake for UnparkThread {
            fn wake(self: Arc<Self>) {
                self.0.unpark();
            }

            fn wake_by_ref(self: &Arc<Self>) {
                self.0.unpark();
            }
        }
        let Some(board) = self.board.as_ref() else {
            return;
        };
        let waker = Waker::from(Arc::new(UnparkThread(std::thread::current())));
        board.set_host_waker(waker);
        while !board.stop_requested() {
            match idle_timeout {
                None => std::thread::park(),
                Some(limit) => {
                    let idle = board.idle_for(&self.read().snapshot);
                    if idle >= limit {
                        break;
                    }
                    std::thread::park_timeout(limit.saturating_sub(idle));
                }
            }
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

    /// Run `job` against the session on its thread, publishing only when it says
    /// the panels have something new. This is for work repeated every frame: a
    /// publish reads the project's files again, and most frames change nothing.
    pub fn update_session<F>(&self, job: F) -> bool
    where
        F: FnOnce(&mut EditorSession) -> bool + Send + 'static,
    {
        let (produced, values) = mpsc::channel();
        self.run(move |session| {
            let changed = job(session);
            if changed {
                session.publish_snapshot();
            }
            let _ = produced.send(changed);
            EditorHostResponse::success(None)
        });
        values.try_recv().unwrap_or(false)
    }

    /// Apply an authoring command and its renderer refresh before publishing it.
    pub fn command<F>(&self, job: F) -> Option<acacia_editor::session::EditorCommandResult>
    where
        F: FnOnce(&mut EditorSession) -> acacia_editor::session::EditorCommandResult + Send + 'static,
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

    /// Report the surface sizes the frontend measured; ticks render at them
    /// from now on.
    pub fn set_surface_metrics(&self, metrics: crate::render_coordinator::tick::EditorSurfaceMetrics) {
        let _ = self.queue_state(move |state| {
            state.set_metrics(metrics);
            EditorHostResponse::success(None)
        });
    }

    /// Have the session thread advance the visible surfaces and background
    /// work from now on, and wake `waker` whenever that, or anything a caller
    /// sent, changed what the frontend shows. The thread ticks while the
    /// session has work, no more often than every `interval`, and blocks
    /// while it has none.
    pub fn run_frames(&self, interval: Duration, waker: Waker) {
        let _ = self.inbox.send(SessionMessage::Frames(interval, waker));
    }

    /// What the session thread made since the frontend last took a frame,
    /// once it made anything new.
    pub fn take_frame(&self) -> Option<SessionFrame> {
        self.feed.take()
    }

    /// Raised whenever something the panels show changed: the snapshot's
    /// contents, the dock, or the state a frame reports. Unlike
    /// [`Self::version`], a publish that changed nothing leaves it alone, and
    /// so does a frame that only carries surface images.
    pub fn revision(&self) -> u64 {
        self.feed.revision()
    }

    /// Raised whenever the dock the frontend draws changed: its layout, its
    /// Window menu or its floating panels. A frontend that synced the dock at
    /// one value has nothing new of the session's to sync until it moves.
    pub fn dock_revision(&self) -> u64 {
        self.feed.dock_revision()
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
        self.queue_state(job)
            .and_then(|replies| replies.recv().ok())
            .unwrap_or_else(Self::closed)
    }

    fn queue_state<F>(&self, job: F) -> Option<Receiver<SessionReply>>
    where
        F: FnOnce(&mut SessionState) -> EditorHostResponse + Send + 'static,
    {
        let (reply, replies) = mpsc::channel();
        self.inbox.send(SessionMessage::Run(Box::new(job), reply)).ok()?;
        Some(replies)
    }

    fn closed() -> SessionReply {
        SessionReply::new(EditorHostResponse::error(
            EditorHostErrorKind::HostFailure,
            SESSION_THREAD_CLOSED,
        ))
    }

    fn stop(&self) {
        let _ = self.inbox.send(SessionMessage::Stop);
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
        F: FnOnce() -> Result<EditorServices, Box<dyn std::error::Error + Send + Sync>> + Send + 'static,
    {
        Self::spawn_state(move || constructor().map(SessionState::live))
    }

    fn spawn_state<F>(constructor: F) -> Result<Self, SessionThreadError>
    where
        F: FnOnce() -> Result<SessionState, Box<dyn std::error::Error + Send + Sync>> + Send + 'static,
    {
        let (commands, messages) = mpsc::channel();
        let inbox = Arc::new(Inbox::new(commands));
        let wakes = inbox.clone();
        let (ready, started) = mpsc::channel();
        let feed = Arc::new(SessionFeed::default());
        let served = feed.clone();
        let thread = std::thread::Builder::new()
            .name(SESSION_THREAD_NAME.to_string())
            .spawn(move || serve(constructor, ready, messages, served, wakes))?;
        let Ok(started) = started.recv() else {
            // The only way the handshake fails is an unwind in `constructor`.
            let _ = thread.join();
            return Err(SessionThreadError::Construction);
        };
        let (snapshots, board) = match started {
            Ok(started) => started,
            Err(error) => {
                let _ = thread.join();
                return Err(SessionThreadError::Initialization(error));
            }
        };
        Ok(Self {
            handle: SessionHandle {
                queries: SnapshotQueryRouter::new(snapshots),
                board,
                inbox,
                feed,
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

/// What the spawner waits on: the snapshots to read, and the board of a session
/// with services.
type SessionReady = (SnapshotHandle, Option<Arc<crate::agentic::Board>>);

/// The session thread's whole life: build the session, publish the handle the
/// spawner waits on, serve messages and tick, drop the session here.
fn serve<F>(
    constructor: F,
    ready: Sender<Result<SessionReady, Box<dyn std::error::Error + Send + Sync>>>,
    messages: Receiver<SessionMessage>,
    feed: Arc<SessionFeed>,
    inbox: Arc<Inbox>,
) where
    F: FnOnce() -> Result<SessionState, Box<dyn std::error::Error + Send + Sync>>,
{
    let mut session = match constructor() {
        Ok(session) => session,
        Err(error) => {
            let _ = ready.send(Err(error));
            return;
        }
    };
    let snapshots = session.with_session(|session| session.snapshot_handle());
    let mut pump = Pump::new(feed, snapshots.clone());
    session.set_waker(Waker::from(inbox.clone()));
    let mut stopping = false;
    // Sampled here too, so a client's first read already has the state to start
    // from. Only this thread samples: another could publish an older snapshot
    // after a newer one and count a revision that never happened.
    let board = session.services().map(|services| {
        services.agentic_board.sample(&snapshots.read());
        services.agentic_board.clone()
    });
    struct StopGuard(Option<Arc<crate::agentic::Board>>);
    impl Drop for StopGuard {
        fn drop(&mut self) {
            if let Some(board) = &self.0 {
                board.mark_stopped();
            }
        }
    }
    let _stop_guard = StopGuard(board.clone());
    if ready.send(Ok((snapshots.clone(), board))).is_err() {
        return;
    }
    loop {
        if stopping {
            // Nothing ticks background work from here on, so only extension code
            // can still finish. Dropping the session stops the jobs runs follow.
            if !session.agentic_handlers_pending() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            let _managed_host = session.managed_scope();
            session.deliver_editor_events();
            continue;
        }
        // A due tick goes first, and at most one message is served between
        // ticks, so neither a busy caller nor a slow tick starves the other.
        if pump.tick_due() {
            let tick = {
                let _managed_host = session.managed_scope();
                let tick = session.tick(&snapshots.read().snapshot);
                session.deliver_editor_events();
                tick
            };
            pump.ticked(tick, session.dock_view());
            pump.make_thumbnails(|wanted| session.thumbnails(wanted, &snapshots.read().snapshot));
            if session.draw_dropped_thumbnails() {
                pump.ask_tick();
            }
        }
        let wait = if session.agentic_pending() {
            Some(
                pump.until_tick()
                    .unwrap_or(Duration::from_millis(20))
                    .min(Duration::from_millis(20)),
            )
        } else {
            pump.until_tick()
        };
        let message = match wait {
            None => messages.recv().ok(),
            Some(wait) => match messages.recv_timeout(wait) {
                Ok(message) => Some(message),
                Err(RecvTimeoutError::Timeout) => {
                    if session.agentic_pending() {
                        let _managed_host = session.managed_scope();
                        session.deliver_editor_events();
                        pump.served(session.dock_view());
                        // A run's step may have left the session work only
                        // a tick does.
                        pump.ask_tick();
                    }
                    continue;
                }
                Err(RecvTimeoutError::Disconnected) => None,
            },
        };
        match message {
            Some(SessionMessage::Run(job, reply)) => {
                let response = {
                    let _managed_host = session.managed_scope();
                    let response = job(&mut session);
                    session.deliver_editor_events();
                    response
                };
                // The caller hears back only once the frontend was told, so a
                // revision read after the reply already covers this message.
                pump.served(session.dock_view());
                // The message may have left the session work only a tick does.
                pump.ask_tick();
                // A dropped reply channel means the caller gave up; the session
                // keeps the effect either way, exactly as an in-thread dispatch
                // would.
                let _ = reply.send(SessionReply::new(response));
            }
            Some(SessionMessage::Submit(job)) => {
                {
                    let _managed_host = session.managed_scope();
                    job(&mut session);
                    session.deliver_editor_events();
                }
                pump.submitted(session.dock_view());
                pump.ask_tick();
            }
            Some(SessionMessage::Frames(interval, waker)) => pump.run_frames(interval, waker),
            Some(SessionMessage::Wake) => {
                // Taken before the tick that looks at what is ready, so
                // nothing that becomes ready during that tick goes unseen.
                inbox.taken();
                pump.ask_tick();
            }
            Some(SessionMessage::Stop) | None => {
                if let Some(services) = session.services() {
                    services.agentic_jobs.borrow_mut().cancel_all();
                }
                stopping = true;
                let _managed_host = session.managed_scope();
                session.deliver_editor_events();
            }
        }
    }
    // Explicit, because it is the point: the session is destroyed on the thread
    // that built it.
    drop(session);
}

#[cfg(test)]
#[path = "tests/session_thread/mod.rs"]
pub(crate) mod tests;
