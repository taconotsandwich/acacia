use std::cell::RefCell;
use std::sync::{
    Mutex,
    atomic::{AtomicBool, Ordering},
};

use crate::{
    CodeLoadReason, CodeUnloadReason, EditorContext, EditorEventKind, EditorPluginSession, on_code_deinitializing,
    on_code_initializing, on_code_loaded, on_code_unloading, on_exiting_edit_mode,
};

static CALLS: Mutex<Vec<String>> = Mutex::new(Vec::new());
thread_local! {
    static REASON_CALLS: RefCell<Vec<String>> = const { RefCell::new(Vec::new()) };
}
static TEST_GATE: Mutex<()> = Mutex::new(());
static FAIL_HOOK: AtomicBool = AtomicBool::new(false);
/// The project root the `loaded` hook last saw.
static PROJECT: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);

#[on_code_loaded(order = 10)]
fn loaded_with_reason(reason: CodeLoadReason) {
    REASON_CALLS.with(|calls| calls.borrow_mut().push(format!("loaded:{reason:?}")));
}

#[on_code_initializing(order = 10)]
fn initializing_with_reason(reason: CodeLoadReason) {
    REASON_CALLS.with(|calls| calls.borrow_mut().push(format!("initializing:{reason:?}")));
}

#[on_code_deinitializing(order = 10)]
fn deinitializing_with_reason(reason: CodeUnloadReason) {
    REASON_CALLS.with(|calls| calls.borrow_mut().push(format!("deinitializing:{reason:?}")));
}

#[on_code_unloading(order = 10)]
fn unloading_with_reason(reason: CodeUnloadReason) {
    REASON_CALLS.with(|calls| calls.borrow_mut().push(format!("unloading:{reason:?}")));
}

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
    assert!(
        session
            .run_hooks_with_arg("codeLoaded", CodeLoadReason::Initial.as_str())
            .is_empty()
    );
    assert!(
        session
            .run_hooks_with_arg("codeInitializing", CodeLoadReason::Initial.as_str())
            .is_empty()
    );
    assert!(session.run_hooks("exitingEditMode").is_empty());
    assert_eq!(
        *CALLS.lock().unwrap(),
        ["first", "loaded", "service", "exitingEditMode"]
    );
    assert_eq!(*PROJECT.lock().unwrap(), None);
    assert!(EditorContext::current().is_err());
}

#[test]
fn empty_and_unknown_code_hook_reasons_are_refused() {
    let _gate = TEST_GATE.lock().unwrap();
    REASON_CALLS.with(|calls| calls.borrow_mut().clear());
    assert!(CodeLoadReason::from_wire("").is_err());
    assert!(CodeLoadReason::from_wire("unknown").is_err());
    assert!(CodeUnloadReason::from_wire("").is_err());
    assert!(CodeUnloadReason::from_wire("unknown").is_err());

    let session = EditorPluginSession::new(|_, _| Ok("service".into()));
    let load_failures = session.run_hooks("codeLoaded");
    assert!(
        load_failures
            .iter()
            .any(|failure| failure.contains("unknown CodeLoadReason ''")),
        "{load_failures:?}"
    );
    let unload_failures = session.run_hooks("codeUnloading");
    assert!(
        unload_failures
            .iter()
            .any(|failure| failure.contains("unknown CodeUnloadReason ''")),
        "{unload_failures:?}"
    );
    assert!(
        REASON_CALLS.with(|calls| calls.borrow().is_empty()),
        "reason-taking hooks must not run when reason is missing"
    );
}

#[test]
fn a_failing_hook_does_not_suppress_later_hooks() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    FAIL_HOOK.store(true, Ordering::Relaxed);
    let session = EditorPluginSession::new(|_, _| Ok("service".into()));
    let failures = session.run_hooks_with_arg("codeLoaded", CodeLoadReason::Initial.as_str());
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
    assert!(
        old.run_hooks_with_arg("codeInitializing", CodeLoadReason::Initial.as_str())
            .is_empty()
    );
    let selection = serde_json::json!({"kind": "selectionChanged", "previous": [], "current": ["node"]});
    assert_eq!(old.call("event", &selection).unwrap(), serde_json::json!([]));
    old.shutdown();
    assert!(old.call("event", &selection).is_err());
    let new = EditorPluginSession::new(|_, _| Ok("new".into()));
    assert!(
        new.run_hooks_with_arg("codeInitializing", CodeLoadReason::Initial.as_str())
            .is_empty()
    );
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
fn editor_lighting_decodes_editor_job_start_and_rejects_malformed_answers() {
    use std::{cell::RefCell, rc::Rc};

    use crate::{EditorJobStart, EditorLighting, EditorLightingError};
    use acacia_editor_protocol::routes::api;
    use serde_json::json;

    let calls = Rc::new(RefCell::new(Vec::<(String, serde_json::Value)>::new()));
    let replies = Rc::new(RefCell::new(std::collections::VecDeque::from([
        json!({"jobId": "session-1:4", "message": "Baking reflection probes."}),
        json!({"jobId": null, "message": "Baked scene lighting."}),
        json!({"jobId": "session-1:5", "message": "Baking scene lighting."}),
        json!({"message": "missing jobId"}),
        json!({"jobId": 7, "message": "wrong type"}),
        json!({"jobId": "session-1:6", "message": "extra", "unexpected": true}),
    ])));
    let calls_cb = Rc::clone(&calls);
    let replies_cb = Rc::clone(&replies);
    let ctx = EditorContext::scoped(
        Rc::new(move |request| {
            let crate::native::HostRequest::Editor { api, arguments } = request else {
                panic!("unexpected host request");
            };
            calls_cb.borrow_mut().push((api, arguments));
            Ok(replies_cb.borrow_mut().pop_front().unwrap())
        }),
        Default::default(),
        None,
    );

    ctx.with(|| {
        assert_eq!(
            EditorLighting::bake_reflections().unwrap(),
            EditorJobStart {
                job_id: Some("session-1:4".into()),
                message: "Baking reflection probes.".into(),
            }
        );
        assert_eq!(
            EditorLighting::bake_scene(None).unwrap(),
            EditorJobStart {
                job_id: None,
                message: "Baked scene lighting.".into(),
            }
        );
        assert_eq!(
            EditorLighting::bake_scene(Some("assets/lighting/high.acaciadata")).unwrap(),
            EditorJobStart {
                job_id: Some("session-1:5".into()),
                message: "Baking scene lighting.".into(),
            }
        );
        for _ in 0..3 {
            let error = EditorLighting::bake_reflections().unwrap_err();
            assert!(
                matches!(error, EditorLightingError::DecodeResponse(_)),
                "expected DecodeResponse, got {error:?}"
            );
        }
    });

    let recorded = calls.borrow();
    assert_eq!(
        recorded[0],
        (api::EDITOR_SESSION_LIGHTING_BAKE_REFLECTIONS.into(), json!({}))
    );
    assert_eq!(recorded[1], (api::PROJECT_LIGHTING_BAKE.into(), json!({})));
    assert_eq!(
        recorded[2],
        (
            api::PROJECT_LIGHTING_BAKE.into(),
            json!({"profile": "assets/lighting/high.acaciadata"})
        )
    );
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
