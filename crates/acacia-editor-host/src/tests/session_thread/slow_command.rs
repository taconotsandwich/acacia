//! The regression gate for the whole split: a real mutating route held on the
//! session thread must not delay a query by so much as a scheduling quantum,
//! because a query never becomes a message at all.
//!
//! The tests here park the session thread inside a host-bound command for a
//! controlled time and measure what happens around it: a burst of queries from
//! three threads, a second mutating route that has to queue, and a shutdown
//! that has to wait. The command is held with a channel released by a timer on
//! a thread of its own -- the thread under test stays free to issue queries, so
//! the measurement is of the handle rather than of a sleep.

use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use acacia_editor_protocol::routes::route_spec;

use super::*;

/// How long the mutating route is held. Five times the query budget, so a query
/// that answered by waiting for the session thread cannot land inside the
/// budget by luck.
const MINIMUM_HOLD: Duration = Duration::from_millis(500);

/// What one query may take while the session thread is held. A query is a
/// snapshot read of a few microseconds; this is the margin for a box building
/// in parallel with eight test threads, and it is still five times under the
/// hold.
const QUERY_BUDGET: Duration = Duration::from_millis(100);

/// The factor between the hold and the slowest query the gate accepts. Below
/// it, "answered from the snapshot" stops being distinguishable from "waited
/// for the session thread".
const SNAPSHOT_MARGIN: u32 = 5;

/// Query routes for the burst: host bound, `Query`, no required arguments and
/// no open project needed, so each one is a real answer through a different
/// part of the query table rather than a requirement error.
const BURST_QUERIES: [&str; 8] = [
    api::SCRIPTING_SCRIPT_RELOAD_STATE,
    api::UNDO_EDITOR_UNDO_CAN_UNDO,
    api::UNDO_EDITOR_UNDO_CAN_REDO,
    api::UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL,
    api::UNDO_EDITOR_UNDO_NEXT_REDO_LABEL,
    api::WORLD_SELECTION_NODES,
    api::WORLD_SELECTION_ACTIVE,
    api::WORLD_WORLD_NODES_GET_ROOT_NODES,
];

/// Passes over `BURST_QUERIES` each source thread makes, and the source threads
/// spawned besides the test thread itself. Sixteen dispatches per source, three
/// sources.
const BURST_ROUNDS: usize = 2;
const BURST_THREADS: usize = 2;

/// What the caller of the held command saw.
struct HeldCommand {
    reply: SessionReply,
    /// Whether the release had already been signalled when the reply arrived.
    /// This is the ordering proof the timing assertions rest on: the queries
    /// below all answered before the release, and the command answered after.
    answered_after_release: bool,
}

/// The other end of a held command.
struct Release {
    release: mpsc::Sender<()>,
    released: Arc<AtomicBool>,
}

impl Release {
    /// Let the held route run. The flag is raised first, so a thread that gets
    /// an answer afterwards can tell that it did.
    fn now(&self) {
        self.released.store(true, Ordering::SeqCst);
        self.release.send(()).expect("release the held command");
    }

    fn flag(&self) -> Arc<AtomicBool> {
        Arc::clone(&self.released)
    }

    fn done(&self) -> bool {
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
fn hold_the_session_thread(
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
                released.recv().expect("wait to be released");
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

/// A timer on a thread of its own, so the thread under test never sleeps and
/// can spend the whole hold issuing queries.
fn timer(hold: Duration) -> mpsc::Receiver<()> {
    let (elapsed, elapsing) = mpsc::channel::<()>();
    std::thread::spawn(move || {
        std::thread::sleep(hold);
        let _ = elapsed.send(());
    });
    elapsing
}

/// One source thread's share of the burst: every route in [`BURST_QUERIES`],
/// timed one at a time, each answer checked while the command is still held.
fn query_burst(handle: &SessionHandle, released: &AtomicBool) -> Vec<Duration> {
    let mut latencies = Vec::with_capacity(BURST_QUERIES.len() * BURST_ROUNDS);
    for _ in 0..BURST_ROUNDS {
        for route in BURST_QUERIES {
            let started = Instant::now();
            let answer = handle.dispatch(EditorHostRequest::new(route));
            latencies.push(started.elapsed());
            assert!(
                !released.load(Ordering::SeqCst),
                "query '{route}' was answered after the held command had been released"
            );
            assert!(
                answer.error.is_none(),
                "query '{route}' while the session thread was held: {answer:?}"
            );
            if route == api::SCRIPTING_SCRIPT_RELOAD_STATE {
                assert_eq!(
                    locked_flag(&answer),
                    Some(false),
                    "query '{route}' observed a command that has not replied yet"
                );
            }
        }
    }
    latencies
}

fn median(latencies: &mut [Duration]) -> Duration {
    latencies.sort_unstable();
    latencies[latencies.len() / 2]
}

/// The gate: with a real mutating route held on the session thread for half a
/// second, forty-eight queries over eight routes from three threads each answer
/// in under a fifth of that hold, and every one of them answers before the
/// command is released. A query that had to wait for the session thread could
/// not do either.
#[test]
fn every_query_in_a_burst_answers_within_budget_while_a_slow_command_is_held() {
    for route in BURST_QUERIES {
        let spec = route_spec(route).unwrap_or_else(|| panic!("route '{route}' is not registered"));
        assert_eq!(
            spec.kind,
            RouteKind::Query,
            "route '{route}' is not a query"
        );
        assert!(
            spec.binding.host().is_some(),
            "route '{route}' is not host bound"
        );
    }
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();

    let (slow, release) = hold_the_session_thread(&handle, api::SCRIPTING_LOCK_SCRIPT_RELOAD);
    let held_since = Instant::now();
    let elapsing = timer(MINIMUM_HOLD);
    let bursts: Vec<JoinHandle<Vec<Duration>>> = (0..BURST_THREADS)
        .map(|_| {
            let handle = handle.clone();
            let released = release.flag();
            std::thread::spawn(move || query_burst(&handle, &released))
        })
        .collect();

    let mut latencies = query_burst(&handle, &release.flag());
    for burst in bursts {
        latencies.extend(burst.join().expect("a query burst thread"));
    }
    elapsing
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the hold timer fired");
    assert!(
        !release.done(),
        "the command was released before the burst finished"
    );
    let hold = held_since.elapsed();
    release.now();

    let worst = *latencies.iter().max().expect("the burst issued queries");
    let middle = median(&mut latencies);
    println!(
        "held command {hold:?}; {} queries over {} routes from {} threads; median {middle:?}; max {worst:?}",
        latencies.len(),
        BURST_QUERIES.len(),
        BURST_THREADS + 1
    );
    assert!(
        latencies.len() >= 20,
        "the burst was too small to be evidence: {} queries",
        latencies.len()
    );
    assert!(hold >= MINIMUM_HOLD, "the command was not held long enough");
    assert!(
        worst < QUERY_BUDGET,
        "a query took {worst:?} while the session thread was held, over the {QUERY_BUDGET:?} budget"
    );
    assert!(
        hold >= worst * SNAPSHOT_MARGIN,
        "the slowest query, {worst:?}, is not clearly under the {hold:?} hold"
    );

    let held = slow.join().expect("the held command's caller");
    assert!(
        held.answered_after_release,
        "the held command replied before it was released"
    );
    assert!(
        held.reply.response.error.is_none(),
        "the held command: {:?}",
        held.reply.response
    );
    assert_eq!(held.reply.hints, vec![EditorRefreshHint::Project]);
    let after = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    assert_eq!(
        locked_flag(&after),
        Some(true),
        "a query after the release did not observe the command"
    );
}

/// A mutating route sent while another is held is queued behind it, not lost
/// and not reordered: it blocks for the rest of the hold, answers only after
/// the release, and its answer is the one that follows the held command --
/// "unlocked" rather than "was not locked" -- with the hints the host repaints
/// from.
#[test]
fn a_mutating_route_issued_during_a_slow_command_is_queued_and_answers_after_it() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();

    let (slow, release) = hold_the_session_thread(&handle, api::SCRIPTING_LOCK_SCRIPT_RELOAD);
    let elapsing = timer(MINIMUM_HOLD);
    let (queuing, queued) = mpsc::channel::<()>();
    let second = std::thread::spawn({
        let handle = handle.clone();
        let released = release.flag();
        move || {
            queuing.send(()).expect("report the second command queuing");
            let started = Instant::now();
            let reply =
                handle.dispatch_reply(EditorHostRequest::new(api::SCRIPTING_UNLOCK_SCRIPT_RELOAD));
            (reply, started.elapsed(), released.load(Ordering::SeqCst))
        }
    });

    queued
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the second command was sent");
    elapsing
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the hold timer fired");
    release.now();

    let held = slow.join().expect("the held command's caller");
    assert!(
        held.reply.response.error.is_none(),
        "the held command: {:?}",
        held.reply.response
    );
    let (reply, waited, after_release) = second.join().expect("the queued command's caller");
    assert!(
        after_release,
        "the queued command answered before the held one was released"
    );
    assert!(
        waited >= MINIMUM_HOLD / 2,
        "the queued command waited only {waited:?}, so it did not queue behind the hold"
    );
    assert!(
        reply.response.error.is_none(),
        "the queued command: {:?}",
        reply.response
    );
    assert_eq!(
        reply.response.message, "Script reload unlocked.",
        "the queued command did not run after the command it was queued behind"
    );
    assert_eq!(locked_flag(&reply.response), Some(false));
    assert_eq!(reply.hints, vec![EditorRefreshHint::Project]);
}

/// Shutdown while a command is held waits for it rather than cutting it off:
/// the join returns only after the release, the held command's effect is in the
/// last published snapshot, and queries keep answering from that snapshot once
/// the thread is gone.
#[test]
fn stopping_while_a_command_is_held_joins_after_it_and_leaves_queries_answering() {
    let temp = tempfile::tempdir().expect("tempdir");
    let thread = spawn_session(&temp);
    let handle = thread.handle();

    let (slow, release) = hold_the_session_thread(&handle, api::SCRIPTING_LOCK_SCRIPT_RELOAD);
    let (stopping, stopped) = mpsc::channel::<()>();
    let stopper = std::thread::spawn({
        let released = release.flag();
        move || {
            stopping.send(()).expect("report the stop being requested");
            let outcome = thread.stop();
            (outcome, released.load(Ordering::SeqCst))
        }
    });

    stopped
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the stop was requested while the command was held");
    release.now();

    let held = slow.join().expect("the held command's caller");
    assert!(
        held.answered_after_release,
        "the held command replied before it was released"
    );
    assert!(
        held.reply.response.error.is_none(),
        "the held command: {:?}",
        held.reply.response
    );
    let (outcome, joined_after_release) = stopper.join().expect("the stopping caller");
    assert!(
        outcome.is_ok(),
        "stopping a thread that was holding a command: {outcome:?}"
    );
    assert!(
        joined_after_release,
        "stop joined before the held command was released"
    );

    let query = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_SCRIPT_RELOAD_STATE));
    assert_eq!(
        locked_flag(&query),
        Some(true),
        "the snapshot the held command published did not outlive the thread"
    );
    let later = handle.dispatch(EditorHostRequest::new(api::SCRIPTING_UNLOCK_SCRIPT_RELOAD));
    assert_eq!(
        later,
        SessionHandle::closed().response,
        "a command after shutdown must report the closed thread"
    );
}
