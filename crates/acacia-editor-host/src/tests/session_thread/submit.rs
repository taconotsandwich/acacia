//! A submitted command runs on the session thread in its turn while its
//! caller goes on, and the frontend hears that it ran.

use std::sync::atomic::{AtomicUsize, Ordering};
use std::task::{Wake, Waker};

use acacia_editor::session::EditorCommandResult;

use super::*;

/// Counts the times the session woke the frontend.
#[derive(Default)]
struct Wakes(AtomicUsize);

impl Wake for Wakes {
    fn wake(self: Arc<Self>) {
        self.wake_by_ref();
    }

    fn wake_by_ref(self: &Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

fn changed_nothing() -> EditorCommandResult {
    EditorCommandResult::no_op("Nothing to do.", "assets", Vec::new())
}

#[test]
fn a_submitted_command_leaves_its_caller_free_while_the_session_thread_is_busy() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let (release, held) = mpsc::channel::<()>();
    let (entered, busy) = mpsc::channel();
    let holder = {
        let handle = handle.clone();
        std::thread::spawn(move || {
            handle.with_session(move |_| {
                entered.send(()).unwrap();
                held.recv_timeout(HANDOFF_TIMEOUT).unwrap();
            })
        })
    };
    busy.recv_timeout(HANDOFF_TIMEOUT).unwrap();

    handle.submit(|_| changed_nothing());
    assert!(handle.take_submitted().is_empty(), "the command waits for its turn");
    assert!(handle.submitting());

    release.send(()).unwrap();
    holder.join().unwrap();
    // Messages are served in order: once this answers, the command ran.
    handle.with_session(|_| ());
    let results = handle.take_submitted();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message, "Nothing to do.");
    assert!(!handle.submitting());
    assert!(handle.take_submitted().is_empty(), "a result is taken once");
    thread.stop().unwrap();
}

#[test]
fn a_submitted_command_wakes_the_frontend_even_when_it_changed_nothing_shown() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    let wakes = Arc::new(Wakes::default());
    // One tick at once, and none again during the test.
    handle.run_frames(Duration::from_secs(3600), Waker::from(wakes.clone()));
    handle.with_session(|_| ());
    let before = wakes.0.load(Ordering::SeqCst);

    handle.submit(|_| changed_nothing());
    handle.with_session(|_| ());

    assert!(wakes.0.load(Ordering::SeqCst) > before);
    assert_eq!(handle.take_submitted().len(), 1);
    thread.stop().unwrap();
}

#[test]
fn a_command_submitted_after_the_thread_stopped_reports_that_it_is_closed() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    thread.stop().unwrap();

    handle.submit(|_| changed_nothing());

    let results = handle.take_submitted();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message, SESSION_THREAD_CLOSED);
    assert!(!handle.submitting());
}

#[test]
fn a_command_submitted_to_the_services_reports_like_any_other() {
    crate::initialize_editor_registry();
    let thread =
        SessionThread::spawn_services(|| EditorServices::headless(EditorSession::new()).map_err(Into::into)).unwrap();
    let handle = thread.handle();
    handle.submit_services(|services| {
        services.session().borrow_mut().set_play_input_trace_paused(true);
        changed_nothing()
    });
    handle.with_session(|_| ());
    let results = handle.take_submitted();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message, "Nothing to do.");
    let published = handle.read();
    assert!(published.snapshot.play_input_trace_paused, "what it changed is shown");
    thread.stop().unwrap();
}

#[test]
fn a_session_without_services_refuses_a_command_that_needs_them() {
    let temp = tempfile::tempdir().unwrap();
    let thread = spawn_session(&temp);
    let handle = thread.handle();
    handle.submit_services(|_| changed_nothing());
    handle.with_session(|_| ());
    let results = handle.take_submitted();
    assert_eq!(results.len(), 1);
    assert_eq!(results[0].message, "The editor services are unavailable.");
    assert!(!handle.submitting());
    thread.stop().unwrap();
}
