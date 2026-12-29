use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use crate::{
    EditorContext, EditorEventKind, EditorPluginSession, on_code_initializing, on_code_loaded, on_exiting_edit_mode,
};

static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static TEST_GATE: Mutex<()> = Mutex::new(());
static FAIL_HOOK: AtomicBool = AtomicBool::new(false);
/// The project root the `loaded` hook last saw.
static PROJECT: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

#[on_code_loaded(order = -2)]
fn first() {
    if FAIL_HOOK.load(Ordering::Relaxed) {
        panic!("expected hook failure");
    }
    CALLS.lock().unwrap().push("first".into());
}

#[on_code_loaded(order = -1)]
fn loaded() {
    CALLS.lock().unwrap().push("loaded".into());
    *PROJECT.lock().unwrap() = EditorContext::current()
        .unwrap()
        .project_root()
        .map(std::path::Path::to_path_buf);
}

#[on_code_initializing]
fn initializing() {
    let editor = EditorContext::current().unwrap();
    editor
        .events
        .subscribe(EditorEventKind::SelectionChanged, |_| {
            CALLS.lock().unwrap().push("selection".into());
        })
        .unwrap();
    let value = editor.invoke("test", serde_json::Value::Null).unwrap();
    CALLS.lock().unwrap().push(value.as_str().unwrap().into());
}

#[on_exiting_edit_mode]
fn exiting_edit_mode() {
    CALLS.lock().unwrap().push("exitingEditMode".into());
}

#[test]
fn code_hooks_execute_in_a_context_and_play_hooks_run() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    let session = EditorPluginSession::new(|_, _| Ok("service".into()));
    assert!(session.run_hooks("codeLoaded").is_empty());
    assert!(session.run_hooks("codeInitializing").is_empty());
    assert!(session.run_hooks("exitingEditMode").is_empty());
    assert_eq!(
        *CALLS.lock().unwrap(),
        ["first", "loaded", "service", "exitingEditMode"]
    );
    assert_eq!(*PROJECT.lock().unwrap(), None);
    assert!(EditorContext::current().is_err());
}

#[test]
fn a_failing_hook_does_not_suppress_later_hooks() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    FAIL_HOOK.store(true, Ordering::Relaxed);
    let session = EditorPluginSession::new(|_, _| Ok("service".into()));
    let failures = session.run_hooks("codeLoaded");
    FAIL_HOOK.store(false, Ordering::Relaxed);
    assert_eq!(failures.len(), 1);
    assert!(failures[0].contains("expected hook failure"));
    assert_eq!(*CALLS.lock().unwrap(), ["loaded"]);
    assert!(EditorContext::current().is_err());
}

#[test]
fn events_reach_subscribers_once_and_unloaded_sessions_never_run() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    let old = EditorPluginSession::new(|_, _| Ok("old".into()));
    assert!(old.run_hooks("codeInitializing").is_empty());
    let selection = serde_json::json!({"kind": "selectionChanged", "previous": [], "current": ["node"]});
    assert_eq!(old.call("event", &selection).unwrap(), serde_json::json!([]));
    old.shutdown();
    assert!(old.call("event", &selection).is_err());
    let new = EditorPluginSession::new(|_, _| Ok("new".into()));
    assert!(new.run_hooks("codeInitializing").is_empty());
    new.call("event", &selection).unwrap();
    assert_eq!(*CALLS.lock().unwrap(), ["old", "selection", "new", "selection"]);
}

#[test]
fn subscriptions_keep_order_allow_removal_and_release_handlers_on_unload() {
    use std::{cell::RefCell, rc::Rc};
    let events = crate::EditorEvents::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let first_calls = Rc::clone(&calls);
    let first = events
        .subscribe(EditorEventKind::UndoChanged, move |_| first_calls.borrow_mut().push(1))
        .unwrap();
    events
        .subscribe(EditorEventKind::UndoChanged, |_| panic!("expected event failure"))
        .unwrap();
    let last_calls = Rc::clone(&calls);
    events
        .subscribe(EditorEventKind::UndoChanged, move |_| last_calls.borrow_mut().push(3))
        .unwrap();
    let event = crate::EditorEvent {
        kind: EditorEventKind::UndoChanged,
        data: serde_json::Value::Null,
    };
    assert_eq!(events.raise(&event).len(), 1);
    assert_eq!(*calls.borrow(), [1, 3]);
    events.unsubscribe(first);
    calls.borrow_mut().clear();
    events.raise(&event);
    assert_eq!(*calls.borrow(), [3]);
    assert!(events.clear().is_empty());
    assert_eq!(Rc::strong_count(&calls), 1);
    assert!(events.subscribe(EditorEventKind::UndoChanged, |_| {}).is_err());
}

#[test]
fn a_panicking_event_handler_is_reported_with_its_panic_message() {
    // Panics only outside an unwind, so a failed assertion below is reported
    // instead of aborting the test binary.
    struct PanicsOnDrop(&'static str);
    impl Drop for PanicsOnDrop {
        fn drop(&mut self) {
            if !std::thread::panicking() {
                panic!("{}", self.0);
            }
        }
    }

    let events = crate::EditorEvents::new();
    let name = "formatted";
    events
        .subscribe(EditorEventKind::UndoChanged, |_| panic!("the literal handler failed"))
        .unwrap();
    events
        .subscribe(EditorEventKind::UndoChanged, move |_| {
            panic!("the {name} handler failed")
        })
        .unwrap();
    let state = PanicsOnDrop("the handler's state failed to drop");
    // The handler borrows the whole state rather than its field, so the
    // closure owns the state and drops it when the handler is dropped.
    events
        .subscribe(EditorEventKind::UndoChanged, move |_| {
            let PanicsOnDrop(message) = &state;
            assert!(!message.is_empty());
        })
        .unwrap();
    let event = crate::EditorEvent {
        kind: EditorEventKind::UndoChanged,
        data: serde_json::Value::Null,
    };
    assert_eq!(
        events.raise(&event),
        [
            "Rust editor event handler panicked: the literal handler failed",
            "Rust editor event handler panicked: the formatted handler failed",
        ]
    );
    assert_eq!(
        events.clear(),
        ["Dropping a Rust editor event handler panicked: the handler's state failed to drop"]
    );
}

#[test]
fn context_subscriptions_need_their_callback_and_a_loaded_session() {
    use std::rc::Rc;
    let context = EditorContext::scoped(Rc::new(|_| Ok(serde_json::Value::Null)), Default::default(), None);
    assert!(
        context.subscribe(EditorEventKind::UndoChanged, |_| {}).is_err(),
        "a context subscribes only inside its callback"
    );
    context.with(|| {
        assert!(context.subscribe(EditorEventKind::UndoChanged, |_| {}).is_ok());
        assert!(context.events.clear().is_empty());
        assert!(
            context.subscribe(EditorEventKind::UndoChanged, |_| {}).is_err(),
            "an unloaded session takes no subscriptions"
        );
    });
}

#[test]
fn unloading_during_an_event_stops_the_remaining_old_handlers() {
    use std::{cell::RefCell, rc::Rc};
    let events = crate::EditorEvents::new();
    let calls = Rc::new(RefCell::new(Vec::new()));
    let closing = events.clone();
    let first = Rc::clone(&calls);
    events
        .subscribe(EditorEventKind::UndoChanged, move |_| {
            first.borrow_mut().push(1);
            assert!(closing.clear().is_empty());
        })
        .unwrap();
    let last = Rc::clone(&calls);
    events
        .subscribe(EditorEventKind::UndoChanged, move |_| last.borrow_mut().push(2))
        .unwrap();
    let event = crate::EditorEvent {
        kind: EditorEventKind::UndoChanged,
        data: serde_json::Value::Null,
    };
    assert!(events.raise(&event).is_empty());
    assert_eq!(*calls.borrow(), [1]);
}

#[test]
fn nested_contexts_restore_after_panics_and_are_unavailable_on_other_threads() {
    use std::rc::Rc;
    let outer = EditorContext::scoped(Rc::new(|_| Ok("outer".into())), Default::default(), None);
    let inner = EditorContext::scoped(Rc::new(|_| Ok("inner".into())), Default::default(), None);
    assert!(EditorContext::current().is_err());
    outer.with(|| {
        assert_eq!(
            EditorContext::current()
                .unwrap()
                .invoke("test", serde_json::Value::Null)
                .unwrap(),
            "outer"
        );
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            inner.with(|| {
                assert_eq!(
                    EditorContext::current()
                        .unwrap()
                        .invoke("test", serde_json::Value::Null)
                        .unwrap(),
                    "inner"
                );
                assert!(outer.invoke("test", serde_json::Value::Null).is_err());
                panic!("expected nested callback failure");
            })
        }));
        assert!(failed.is_err());
        assert_eq!(
            EditorContext::current()
                .unwrap()
                .invoke("test", serde_json::Value::Null)
                .unwrap(),
            "outer"
        );
        assert!(std::thread::spawn(|| EditorContext::current().is_err()).join().unwrap());
    });
    assert!(EditorContext::current().is_err());
    assert!(outer.invoke("test", serde_json::Value::Null).is_err());
}

#[test]
fn subscribed_mask_tracks_dynamic_subscribe_unsubscribe_and_session_shutdown() {
    let events = crate::EditorEvents::new();
    assert_eq!(events.subscribed_mask(), 0);

    let first = events.subscribe(EditorEventKind::ConsoleEntryReceived, |_| {}).unwrap();
    let second = events.subscribe(EditorEventKind::ConsoleEntryReceived, |_| {}).unwrap();
    let third = events
        .subscribe(EditorEventKind::ProfilerFrameReceived, |_| {})
        .unwrap();
    assert_eq!(
        events.subscribed_mask(),
        EditorEventKind::ConsoleEntryReceived.bit() | EditorEventKind::ProfilerFrameReceived.bit()
    );

    events.unsubscribe(first);
    assert_eq!(
        events.subscribed_mask(),
        EditorEventKind::ConsoleEntryReceived.bit() | EditorEventKind::ProfilerFrameReceived.bit(),
        "removing one of two subscribers for a kind keeps that kind subscribed"
    );

    events.unsubscribe(second);
    assert_eq!(events.subscribed_mask(), EditorEventKind::ProfilerFrameReceived.bit());

    events.unsubscribe(third);
    assert_eq!(events.subscribed_mask(), 0);

    let _ = events.subscribe(EditorEventKind::UndoChanged, |_| {}).unwrap();
    assert_eq!(events.subscribed_mask(), EditorEventKind::UndoChanged.bit());
    assert!(events.clear().is_empty());
    assert_eq!(events.subscribed_mask(), 0);
}

#[test]
fn misused_hooks_gizmos_overlays_and_settings_pages_fail_to_compile() {
    let cases = trybuild::TestCases::new();
    cases.compile_fail("tests/fixtures/editor_draw_gizmo_arguments.rs");
    cases.compile_fail("tests/fixtures/editor_hook_signature.rs");
    cases.compile_fail("tests/fixtures/editor_overlay_declaration.rs");
    cases.compile_fail("tests/fixtures/editor_settings_page_declaration.rs");
}

mod action_reads;
mod commands;
mod curve;
mod gizmos;
#[cfg(feature = "graph")]
mod graph_schemas;
#[cfg(feature = "graph")]
mod graphs;
mod input;
mod linked;
mod presentation_writes;
mod processors;
mod tools;
mod windows;
mod windows_edges;
