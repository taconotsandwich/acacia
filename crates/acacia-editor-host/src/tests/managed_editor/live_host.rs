use super::*;
use crate::{
    editor_services::EditorServiceInputs, session_thread::SessionThread, test_support::world_view::TestWorldView,
};
use acacia_editor_protocol::{EditorHostError, EditorHostRequest, routes::api};

fn invoke(api: &str) -> EditorHostResponse {
    let request = acacia_editor_protocol::encode_request(&EditorHostRequest::new(api)).unwrap();
    // SAFETY: `request` is a live `Vec<u8>` whose exact length is passed, so `length` bytes are
    // readable for the call; the null `output` with capacity `0` is the documented size-only case,
    // so `dispatch` writes nothing.
    let length = unsafe { dispatch(request.as_ptr(), request.len() as i32, std::ptr::null_mut(), 0) };
    assert!(length > 0);
    let mut output = vec![0; length as usize];
    assert_eq!(
        // SAFETY: A null request with length `0` asks `dispatch` to copy the cached response;
        // `output` is a live, writable `Vec` of exactly `length` bytes (positive, asserted above)
        // and does not overlap any request buffer.
        unsafe { dispatch(std::ptr::null(), 0, output.as_mut_ptr(), length) },
        length
    );
    acacia_editor_protocol::decode_response(std::str::from_utf8(&output).unwrap()).unwrap()
}

/// A session thread whose services have every world view.
fn spawn_session() -> SessionThread {
    SessionThread::spawn_services(|| {
        let (_, logs) = acacia_console::LogCollector::channel();
        EditorServices::new(EditorServiceInputs {
            session: Rc::new(RefCell::new(acacia_editor::session::EditorSession::new())),
            managed_editor: Rc::default(),
            dock: acacia_editor::dock::controller::DockState::new(),
            world_views: Some(crate::world_view::WorldViews {
                viewport: Box::new(TestWorldView::new(1, 1)),
                asset_preview: Box::new(TestWorldView::new(1, 1)),
                game_view: Box::new(TestWorldView::new(1, 1)),
                thumbnails: Box::new(TestWorldView::new(1, 1)),
            }),
            logs,
        })
        .map_err(Into::into)
    })
    .unwrap()
}

#[test]
fn callbacks_reach_the_live_session_only_on_its_owner_thread() {
    crate::initialize_editor_registry();
    let thread = spawn_session();
    let handle = thread.handle();
    assert!(!invoke(api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD).is_success());
    let response = handle
        .with_services(|_| invoke(api::EDITOR_SESSION_SCRIPTING_LOCK_SCRIPT_RELOAD))
        .unwrap();
    assert!(response.is_success(), "{response:?}");
    let response = handle.dispatch(EditorHostRequest::new(
        api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE,
    ));
    let acacia_editor_protocol::EditorHostValue::Object(fields) = response.value.unwrap() else {
        panic!("reload state must be an object")
    };
    assert_eq!(fields["locked"].as_bool(), Some(true));
    let (detached, restored) = handle
        .with_services(|_| {
            let detached = {
                let _detached = DetachedHostScope::enter();
                invoke(api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE)
            };
            (detached, invoke(api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE))
        })
        .unwrap();
    assert!(!detached.is_success(), "{detached:?}");
    assert!(restored.is_success(), "{restored:?}");
    assert!(!invoke(api::EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD).is_success());
    thread.stop().unwrap();
    assert!(!invoke(api::EDITOR_SESSION_SCRIPTING_UNLOCK_SCRIPT_RELOAD).is_success());
}

#[test]
fn a_detached_host_says_why_it_refuses_a_call() {
    crate::initialize_editor_registry();
    const DETACHED: &str = "The editor host is detached: this code runs inside an editor call that holds the \
                            session, so a call back into the editor is refused instead of re-entering it.";
    let refusal = |response: EditorHostResponse| response.error.map(|error| (error.kind, error.message));
    let state = api::EDITOR_SESSION_SCRIPTING_SCRIPT_RELOAD_STATE;
    let thread = spawn_session();
    let (detached, cut_off, linked) = thread
        .handle()
        .with_services(|_| {
            let detached = {
                let _detached = DetachedHostScope::enter();
                invoke(state)
            };
            let cut_off = {
                let _detached = HostScope::detach();
                invoke(state)
            };
            let linked = {
                let _detached = DetachedHostScope::enter();
                linked_dispatch(acacia_editor_rs::native::HostRequest::Editor {
                    api: state.to_owned(),
                    arguments: serde_json::json!({}),
                })
            };
            (detached, cut_off, linked)
        })
        .unwrap();
    thread.stop().unwrap();

    let refused = Some((EditorHostErrorKind::MissingRoute, DETACHED.to_owned()));
    assert_eq!(refusal(detached), refused);
    assert_eq!(refusal(cut_off), refused);
    assert_eq!(
        linked,
        Err(EditorHostError {
            kind: EditorHostErrorKind::MissingRoute,
            message: DETACHED.to_owned(),
        })
    );
    assert_eq!(
        refusal(invoke(state)),
        Some((
            EditorHostErrorKind::MissingRoute,
            "The editor host is not available on this thread.".to_owned()
        ))
    );
}

#[test]
fn linked_dispatch_preserves_host_error_kinds() {
    crate::initialize_editor_registry();
    let thread = spawn_session();
    let (missing, invalid_args, state_error) = thread
        .handle()
        .with_services(|_| {
            let missing = linked_dispatch(acacia_editor_rs::native::HostRequest::Editor {
                api: "Acacia.Editor.Session.NoSuchRoute".to_owned(),
                arguments: serde_json::json!({}),
            });
            let invalid_args = linked_dispatch(acacia_editor_rs::native::HostRequest::Editor {
                api: api::EDITOR_SESSION_WORLD_NODES_RENAME.to_owned(),
                arguments: serde_json::json!({}),
            });
            let state_error = linked_dispatch(acacia_editor_rs::native::HostRequest::Editor {
                api: api::EDITOR_SESSION_WORLD_NODES_RENAME.to_owned(),
                arguments: serde_json::json!({"node": "missing", "name": "Next"}),
            });
            (missing, invalid_args, state_error)
        })
        .unwrap();
    thread.stop().unwrap();

    assert_eq!(missing.unwrap_err().kind, EditorHostErrorKind::MissingRoute);
    assert_eq!(invalid_args.unwrap_err().kind, EditorHostErrorKind::InvalidArguments);
    assert_eq!(state_error.unwrap_err().kind, EditorHostErrorKind::State);
}

#[test]
fn reports_from_the_editor_code_reach_the_editor_console() {
    crate::initialize_editor_registry();
    use tracing_subscriber::layer::SubscriberExt;

    let (sender, logs) = acacia_console::LogCollector::channel();
    let subscriber = tracing_subscriber::registry().with(acacia_console::ConsoleTracingLayer::new(sender));
    acacia_tracing_test_support::with_subscriber(subscriber, || {
        let warning = "The previous editor code is still loaded after a reload.";
        // SAFETY: `warning` is a `&'static str`, so `as_ptr()` points to `warning.len()`
        // initialized UTF-8 bytes that outlive the call, and that length fits in `i32`.
        unsafe { report(REPORT_WARNING, warning.as_ptr(), warning.len() as i32) };
        let error = "Acacia editor hook failed";
        // SAFETY: `error` is a string literal: its pointer stays valid for the whole program and
        // `error.len()` is its exact byte count, so `report` reads only initialized bytes.
        unsafe { report(REPORT_ERROR, error.as_ptr(), error.len() as i32) };
    });
    let mut session = acacia_editor::session::EditorSession::new();
    crate::logs::LogService::new(logs).drain_into(&mut session, 10);

    let entries: Vec<_> = session
        .snapshot()
        .console_entries
        .iter()
        .filter(|entry| entry.source == "editor extensions")
        .map(|entry| (entry.level, entry.message.clone()))
        .collect();
    assert_eq!(
        entries,
        [
            (
                acacia_editor::state::ConsoleLevel::Warn,
                "The previous editor code is still loaded after a reload.".to_owned()
            ),
            (
                acacia_editor::state::ConsoleLevel::Error,
                "Acacia editor hook failed".to_owned()
            ),
        ]
    );
}

/// Counts the times it was woken.
#[derive(Default)]
struct Wakes(std::sync::atomic::AtomicUsize);

impl std::task::Wake for Wakes {
    fn wake(self: std::sync::Arc<Self>) {
        self.0.fetch_add(1, Ordering::SeqCst);
    }
}

impl Wakes {
    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

#[test]
fn the_wake_call_wakes_the_thread_its_token_names_and_no_other() {
    let wakes = std::sync::Arc::new(Wakes::default());
    set_session_waker(Waker::from(wakes.clone()));
    let own = session_token();
    let other = std::thread::spawn(session_token).join().unwrap();
    assert_ne!(own, other, "each thread has a token of its own");
    assert_eq!(session_token(), own, "a thread keeps its token");

    wake_session(own);
    wake_session(own);
    assert_eq!(wakes.count(), 2, "every call wakes");

    wake_session(other);
    wake_session(0);
    assert_eq!(wakes.count(), 2, "a thread that set no waker is not woken");
}

#[test]
fn a_waker_set_again_takes_the_place_of_the_threads_last() {
    let first = std::sync::Arc::new(Wakes::default());
    let second = std::sync::Arc::new(Wakes::default());
    set_session_waker(Waker::from(first.clone()));

    set_session_waker(Waker::from(second.clone()));
    wake_session(session_token());

    assert_eq!((first.count(), second.count()), (0, 1));
    assert_eq!(
        std::sync::Arc::strong_count(&first),
        1,
        "the replaced waker was dropped"
    );
}

#[test]
fn a_thread_that_ended_takes_its_waker_with_it() {
    let wakes = std::sync::Arc::new(Wakes::default());
    let waker = Waker::from(wakes.clone());
    let token = std::thread::spawn(move || {
        set_session_waker(waker);
        let token = session_token();
        wake_session(token);
        token
    })
    .join()
    .unwrap();
    assert_eq!(wakes.count(), 1);

    wake_session(token);

    assert_eq!(wakes.count(), 1);
    assert_eq!(
        std::sync::Arc::strong_count(&wakes),
        1,
        "the waker went with the thread"
    );
}

#[test]
fn the_refresh_call_sets_the_threads_flag_and_wakes_it() {
    let wakes = std::sync::Arc::new(Wakes::default());
    set_session_waker(Waker::from(wakes.clone()));
    let own = session_token();
    let other = std::thread::spawn(session_token).join().unwrap();
    let _ = take_managed_refresh();

    refresh_session(other);
    refresh_session(0);
    assert!(!take_managed_refresh(), "other tokens do not mark this thread");
    assert_eq!(wakes.count(), 0);

    refresh_session(own);
    assert_eq!(wakes.count(), 1, "refresh wakes the session thread");
    assert!(take_managed_refresh(), "refresh sets the session flag");
    assert!(!take_managed_refresh(), "taking the flag clears it");
}

#[test]
fn set_event_subscriptions_tracks_bits_per_thread_and_wakes_on_added_kinds() {
    use acacia_editor_protocol::events::EditorEventKind;

    let wakes = std::sync::Arc::new(Wakes::default());
    set_session_waker(Waker::from(wakes.clone()));
    let own = session_token();
    let other = std::thread::spawn(session_token).join().unwrap();

    set_event_subscriptions(own, 0);
    assert!(!managed_event_subscribed(EditorEventKind::ConsoleEntryReceived));
    assert!(!managed_event_subscribed(EditorEventKind::ProfilerFrameReceived));
    let before = wakes.count();

    set_event_subscriptions(other, EditorEventKind::ProfilerFrameReceived.bit());
    assert!(!managed_event_subscribed(EditorEventKind::ProfilerFrameReceived));
    assert_eq!(wakes.count(), before);

    set_event_subscriptions(own, EditorEventKind::ProfilerFrameReceived.bit());
    assert!(managed_event_subscribed(EditorEventKind::ProfilerFrameReceived));
    assert!(!managed_event_subscribed(EditorEventKind::ConsoleEntryReceived));
    assert_eq!(
        wakes.count(),
        before + 1,
        "adding a subscription wakes the session thread"
    );

    set_event_subscriptions(own, 0);
    assert!(!managed_event_subscribed(EditorEventKind::ProfilerFrameReceived));
    assert_eq!(wakes.count(), before + 1, "clearing subscriptions does not wake");
}
