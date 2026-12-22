#[cfg(feature = "benchmarks")]
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};

use acacia_editor::host::EditorHost;
#[cfg(feature = "benchmarks")]
use acacia_editor::recent::LauncherService;
use acacia_editor_protocol::{
    EditorHostValue,
    routes::{RouteKind, api, route_spec},
};

use super::*;

const HANDOFF_TIMEOUT: Duration = Duration::from_secs(30);
#[cfg(feature = "benchmarks")]
pub const MINIMUM_HOLD: Duration = Duration::from_millis(500);
#[cfg(feature = "benchmarks")]
pub const QUERY_BUDGET: Duration = Duration::from_millis(100);

pub(crate) fn validate_queries() {
    for route in BURST_QUERIES {
        let spec = route_spec(route).unwrap_or_else(|| panic!("route '{route}' is not registered"));
        assert_eq!(spec.kind, RouteKind::Query, "route '{route}' is not a query");
        assert!(spec.binding.host().is_some(), "route '{route}' is not host bound");
    }
}

fn locked_flag(response: &EditorHostResponse) -> Option<bool> {
    let EditorHostValue::Object(fields) = response.value.as_ref()? else {
        return None;
    };
    match fields.get("locked")? {
        EditorHostValue::Bool(locked) => Some(*locked),
        _ => None,
    }
}

#[cfg(feature = "benchmarks")]
fn spawn_session(recents: PathBuf) -> SessionThread {
    SessionThread::spawn(move || EditorSession::default().with_launcher(LauncherService::with_recents_path(recents)))
        .expect("spawn the query benchmark session")
}

#[cfg(test)]
pub(crate) fn queue_mutating_route(handle: &SessionHandle, route: &'static str) -> Receiver<SessionReply> {
    let (reply, received) = mpsc::channel();
    handle
        .commands
        .lock()
        .unwrap()
        .send(SessionMessage::Run(
            Box::new(move |state| state.dispatch(EditorHostRequest::new(route))),
            reply,
        ))
        .expect("queue the second mutating route");
    received
}

/// Query routes for the burst: host bound, `Query`, no required arguments and
/// no open project needed, so each one is a real answer through a different
/// part of the query table rather than a requirement error.
pub(crate) const BURST_QUERIES: [&str; 8] = [
    api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
    api::EDITOR_SESSION_UNDO_CAN_UNDO,
    api::EDITOR_SESSION_UNDO_CAN_REDO,
    api::EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL,
    api::EDITOR_SESSION_UNDO_NEXT_REDO_LABEL,
    api::EDITOR_SESSION_SELECTION_NODES,
    api::EDITOR_SESSION_SELECTION_ACTIVE,
    api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES,
];

/// Passes over `BURST_QUERIES` each source thread makes, and the source threads
/// spawned besides the test thread itself. Sixteen dispatches per source, three
/// sources.
pub(crate) const BURST_ROUNDS: usize = 2;
pub(crate) const BURST_THREADS: usize = 2;

/// What the caller of the held command saw.
pub(crate) struct HeldCommand {
    pub(crate) reply: SessionReply,
    /// Whether the release had already been signalled when the reply arrived.
    /// This is the ordering proof the timing assertions rest on: the queries
    /// below all answered before the release, and the command answered after.
    pub(crate) answered_after_release: bool,
}

/// The other end of a held command.
pub(crate) struct Release {
    release: mpsc::Sender<()>,
    released: Arc<AtomicBool>,
}

impl Release {
    /// Let the held route run. The flag is raised first, so a thread that gets
    /// an answer afterwards can tell that it did.
    pub(crate) fn now(&self) {
        self.released.store(true, Ordering::SeqCst);
        self.release.send(()).expect("release the held command");
    }

    pub(crate) fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.released)
    }

    pub(crate) fn done(&self) -> bool {
        self.released.load(Ordering::SeqCst)
    }
}

/// Park the session thread inside a real mutating route.
///
/// The job reports that it is running, waits to be released, and only then
/// dispatches `route` through [`EditorHost`], so the session thread is occupied
/// by a genuine host-bound command -- not by a sleep standing in for one -- for
/// as long as the caller keeps it. Returns once the session thread is provably
/// inside the job.
pub(crate) fn hold_the_session_thread(
    handle: &SessionHandle,
    route: &'static str,
) -> (JoinHandle<HeldCommand>, Release) {
    let (started, running) = mpsc::channel::<()>();
    let (release, released) = mpsc::channel::<()>();
    let flag = Arc::new(AtomicBool::new(false));
    let caller = std::thread::spawn({
        let handle = handle.clone();
        let flag = Arc::clone(&flag);
        move || {
            let reply = handle.run(move |session| {
                started.send(()).expect("report the held command started");
                released
                    .recv_timeout(HANDOFF_TIMEOUT)
                    .expect("the held command was not released before its hang deadline");
                EditorHost.dispatch(session, EditorHostRequest::new(route))
            });
            HeldCommand {
                answered_after_release: flag.load(Ordering::SeqCst),
                reply,
            }
        }
    });
    running
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the session thread picked up the held command");
    (
        caller,
        Release {
            release,
            released: flag,
        },
    )
}

/// One source thread's share of the burst: every route in [`BURST_QUERIES`],
/// each answer checked while the command is still held.
pub(crate) fn query_burst(
    handle: &SessionHandle,
    released: &AtomicBool,
    mut dispatch: impl FnMut(&SessionHandle, EditorHostRequest) -> EditorHostResponse,
) -> usize {
    let mut count = 0;
    for _ in 0..BURST_ROUNDS {
        for route in BURST_QUERIES {
            let answer = dispatch(handle, EditorHostRequest::new(route));
            count += 1;
            assert!(
                !released.load(Ordering::SeqCst),
                "query '{route}' was answered after the held command had been released"
            );
            assert!(
                answer.error.is_none(),
                "query '{route}' while the session thread was held: {answer:?}"
            );
            if route == api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE {
                assert_eq!(
                    locked_flag(&answer),
                    Some(false),
                    "query '{route}' observed a command that has not replied yet"
                );
            }
        }
    }
    count
}

#[cfg(feature = "benchmarks")]
pub struct QueryMeasurements {
    pub latencies: Vec<Duration>,
    pub queued_wait: Duration,
}

#[cfg(feature = "benchmarks")]
fn timer() -> Receiver<()> {
    let (elapsed, elapsing) = mpsc::channel();
    std::thread::spawn(move || {
        std::thread::sleep(MINIMUM_HOLD);
        let _ = elapsed.send(());
    });
    elapsing
}

#[cfg(feature = "benchmarks")]
fn timed_burst(handle: &SessionHandle, released: &AtomicBool) -> Vec<Duration> {
    let mut latencies = Vec::with_capacity(BURST_QUERIES.len() * BURST_ROUNDS);
    query_burst(handle, released, |handle, request| {
        let started = std::time::Instant::now();
        let answer = handle.dispatch(request);
        latencies.push(started.elapsed());
        answer
    });
    latencies
}

#[cfg(feature = "benchmarks")]
pub fn measure(recents: PathBuf) -> QueryMeasurements {
    validate_queries();
    let thread = spawn_session(recents.clone());
    let handle = thread.handle();
    let (slow, release) = hold_the_session_thread(&handle, api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD);
    let elapsing = timer();
    let bursts: Vec<_> = (0..BURST_THREADS)
        .map(|_| {
            let handle = handle.clone();
            let flag = release.flag();
            std::thread::spawn(move || timed_burst(&handle, &flag))
        })
        .collect();
    let mut latencies = timed_burst(&handle, &release.flag());
    for burst in bursts {
        latencies.extend(burst.join().expect("a query burst thread"));
    }
    elapsing
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the benchmark hold timer fired");
    assert!(!release.done());
    release.now();
    let held = slow.join().expect("the held command's caller");
    assert!(held.answered_after_release);
    assert!(held.reply.response.error.is_none());
    assert_eq!(held.reply.hints, vec![EditorRefreshHint::Project]);
    assert_eq!(
        locked_flag(&handle.dispatch(EditorHostRequest::new(
            api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE
        ))),
        Some(true)
    );
    thread.stop().unwrap();

    let thread = spawn_session(recents);
    let handle = thread.handle();
    let (slow, release) = hold_the_session_thread(&handle, api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD);
    let (queuing, queued) = mpsc::channel();
    let second = std::thread::spawn({
        let flag = release.flag();
        move || {
            let started = std::time::Instant::now();
            queuing.send(()).unwrap();
            let reply = handle.dispatch_reply(EditorHostRequest::new(
                api::EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD,
            ));
            (reply, started.elapsed(), flag.load(Ordering::SeqCst))
        }
    });
    queued.recv_timeout(HANDOFF_TIMEOUT).unwrap();
    let elapsing = timer();
    elapsing.recv_timeout(HANDOFF_TIMEOUT).unwrap();
    release.now();
    assert!(slow.join().unwrap().reply.response.error.is_none());
    let (reply, queued_wait, after_release) = second.join().unwrap();
    assert!(after_release);
    assert!(reply.response.error.is_none());
    assert_eq!(reply.response.message, "Script reload unlocked.");
    assert_eq!(locked_flag(&reply.response), Some(false));
    assert_eq!(reply.hints, vec![EditorRefreshHint::Project]);
    thread.stop().unwrap();
    QueryMeasurements { latencies, queued_wait }
}
