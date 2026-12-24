//! What reaches the session thread's inbox as a wake, from the threads that
//! have something ready for it.

use super::*;
use crate::agentic::Board;
use crate::session_thread::WantedThumbnails;

/// A handle no thread serves, and the receiving end of its inbox.
fn unserved_handle(temp: &tempfile::TempDir, board: Option<Board>) -> (SessionHandle, Receiver<SessionMessage>) {
    let session = isolated_session(temp.path().join("user"));
    let (commands, messages) = mpsc::channel();
    let handle = SessionHandle {
        queries: SnapshotQueryRouter::new(session.snapshot_handle()),
        board: board.map(Arc::new),
        inbox: Arc::new(Inbox::new(commands)),
        feed: Arc::new(SessionFeed::default()),
        #[cfg(feature = "test-support")]
        command_observers: Default::default(),
    };
    (handle, messages)
}

/// The wakes that wait in the inbox, taken out of it.
fn wakes(messages: &Receiver<SessionMessage>) -> usize {
    messages
        .try_iter()
        .filter(|message| matches!(message, SessionMessage::Wake))
        .count()
}

fn wanting(path: &str) -> WantedThumbnails {
    WantedThumbnails::from([("project".to_owned(), [path.to_owned()].into())])
}

#[test]
fn a_wake_is_one_message_until_the_thread_takes_it() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, messages) = unserved_handle(&temp, None);

    handle.inbox.rouse();
    handle.inbox.rouse();
    assert_eq!(wakes(&messages), 1, "one wake stands for all that is ready");
    handle.inbox.rouse();
    assert_eq!(wakes(&messages), 0, "the thread has not taken the wake it was sent");

    handle.inbox.taken();
    handle.inbox.rouse();
    assert_eq!(
        wakes(&messages),
        1,
        "what is ready after the thread took it wakes again"
    );
}

#[test]
fn the_inbox_is_a_waker_that_sends_the_thread_a_wake() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, messages) = unserved_handle(&temp, None);
    let waker = Waker::from(handle.inbox.clone());

    waker.wake_by_ref();
    assert_eq!(wakes(&messages), 1);

    handle.inbox.taken();
    waker.wake();
    assert_eq!(wakes(&messages), 1);
}

#[test]
fn naming_other_thumbnails_wakes_the_thread_and_naming_the_same_does_not() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, messages) = unserved_handle(&temp, None);

    handle.thumbnails(&WantedThumbnails::new());
    assert_eq!(wakes(&messages), 0, "nothing is wanted, as before");

    handle.thumbnails(&wanting("assets/one.png"));
    assert_eq!(wakes(&messages), 1);
    handle.inbox.taken();

    handle.thumbnails(&wanting("assets/one.png"));
    assert_eq!(wakes(&messages), 0, "the thread already knows of these");

    handle.thumbnails(&wanting("assets/two.png"));
    assert_eq!(wakes(&messages), 1);
}

#[test]
fn a_close_asked_off_the_thread_wakes_it_to_hand_the_request_on() {
    let temp = tempfile::tempdir().unwrap();
    let (handle, messages) = unserved_handle(&temp, Some(Board::default()));

    let status = handle.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_STATUS));
    assert!(status.is_success(), "{status:?}");
    assert_eq!(wakes(&messages), 0, "an answer that leaves the thread nothing to do");

    let closed = handle.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_CLOSE));
    assert!(closed.is_success(), "{closed:?}");
    assert_eq!(wakes(&messages), 1);
    handle.inbox.taken();

    // The thread's tick takes the request; no later answer wakes for it.
    assert!(handle.board.as_ref().unwrap().take_window_close());
    handle.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_STATUS));
    assert_eq!(wakes(&messages), 0);
}

#[test]
fn a_headless_editor_asked_to_close_has_no_window_to_tell() {
    let temp = tempfile::tempdir().unwrap();
    let board = Board::default();
    board.set_headless(true);
    let (handle, messages) = unserved_handle(&temp, Some(board));

    let closed = handle.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_CLOSE));

    assert!(closed.is_success(), "{closed:?}");
    assert!(handle.board.as_ref().unwrap().closing());
    assert_eq!(wakes(&messages), 0);
}
