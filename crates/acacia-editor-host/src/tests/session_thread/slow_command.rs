//! Queries answer from the published snapshot while commands remain ordered.

use super::*;
use crate::session_thread::workload::{
    BURST_THREADS, hold_the_session_thread, query_burst, queue_mutating_route, validate_queries,
};
use std::sync::atomic::Ordering;

#[test]
fn every_query_in_a_burst_answers_while_a_slow_command_is_held() {
    crate::initialize_editor_registry();
    let (completed, completion) = mpsc::channel();
    let caller = std::thread::spawn(move || {
        validate_queries();
        let temp = tempfile::tempdir().expect("tempdir");
        let thread = spawn_session(&temp);
        let handle = thread.handle();

        let (slow, release) = hold_the_session_thread(&handle, api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD);
        let bursts: Vec<JoinHandle<usize>> = (0..BURST_THREADS)
            .map(|_| {
                let handle = handle.clone();
                let released = release.flag();
                std::thread::spawn(move || query_burst(&handle, &released, SessionHandle::dispatch))
            })
            .collect();

        let mut count = query_burst(&handle, &release.flag(), SessionHandle::dispatch);
        for burst in bursts {
            count += burst.join().expect("a query burst thread");
        }
        assert!(!release.done(), "the command was released before the burst finished");
        assert_eq!(count, 48);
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
        assert_eq!(held.reply.hints, vec![EditorRefreshHint::Project]);
        let after = handle.dispatch(EditorHostRequest::new(
            api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
        ));
        assert_eq!(
            locked_flag(&after),
            Some(true),
            "a query after the release did not observe the command"
        );
        let _ = completed.send(());
    });
    completion
        .recv_timeout(Duration::from_secs(10))
        .expect("query burst did not answer while the command was held before the correctness deadline");
    caller.join().expect("the query burst caller");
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

    let (slow, release) = hold_the_session_thread(&handle, api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD);
    let second = queue_mutating_route(&handle, api::EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD);
    assert!(matches!(second.try_recv(), Err(mpsc::TryRecvError::Empty)));
    release.now();

    let held = slow.join().expect("the held command's caller");
    assert!(
        held.reply.response.error.is_none(),
        "the held command: {:?}",
        held.reply.response
    );
    let reply = second
        .recv_timeout(HANDOFF_TIMEOUT)
        .expect("the queued command replied");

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

    let (slow, release) = hold_the_session_thread(&handle, api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD);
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
    assert!(joined_after_release, "stop joined before the held command was released");

    let query = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
    ));
    assert_eq!(
        locked_flag(&query),
        Some(true),
        "the snapshot the held command published did not outlive the thread"
    );
    let later = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD,
    ));
    assert_eq!(
        later,
        SessionHandle::closed().response,
        "a command after shutdown must report the closed thread"
    );
}
