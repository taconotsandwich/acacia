use std::{cell::RefCell, collections::BTreeSet, rc::Rc};

use acacia_editor_protocol::{EditorHostError, EditorHostErrorKind};
use serde_json::{Value, json};

use super::{CALLS, PROJECT, REASON_CALLS, TEST_GATE};
use crate::{
    CodeLoadReason, CodeUnloadReason, EditorSessionError, LinkedEditorError, LinkedEditorSession, LinkedEditors,
    PackageAssetError,
    native::{HostRequest, SavedWindowError},
};

/// The plugin name the extensions declared by this crate's tests carry.
const PLUGIN: &str = "acacia_editor_rs";

fn plugins(names: &[&str]) -> BTreeSet<String> {
    names.iter().map(|name| (*name).to_owned()).collect()
}

fn host(requests: &Rc<RefCell<Vec<String>>>) -> Box<dyn Fn(HostRequest) -> Result<Value, EditorHostError>> {
    let requests = Rc::clone(requests);
    Box::new(move |request| match request {
        HostRequest::Editor { api, .. } => {
            requests.borrow_mut().push(api);
            Ok("linked".into())
        }
        HostRequest::ClaimToken => Ok(json!(1_u64 << 63)),
        HostRequest::Presentation { .. } => Err(EditorHostError {
            kind: EditorHostErrorKind::State,
            message: "No presentation in this test".into(),
        }),
    })
}

#[test]
fn a_linked_session_runs_load_hooks_against_the_host_as_values() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    REASON_CALLS.with(|calls| calls.borrow_mut().clear());
    let requests = Rc::new(RefCell::new(Vec::new()));
    let linked = LinkedEditorSession::default();
    assert!(!linked.is_running());

    let failures = linked
        .initialize(
            &plugins(&[PLUGIN]),
            Some(std::path::Path::new("/projects/game")),
            &Value::Null,
            CodeLoadReason::Initial,
            host(&requests),
        )
        .unwrap();
    assert_eq!(failures, json!([]));
    assert_eq!(
        PROJECT.lock().unwrap().as_deref(),
        Some(std::path::Path::new("/projects/game"))
    );
    assert!(linked.is_running());
    assert_eq!(*CALLS.lock().unwrap(), ["first", "loaded", "linked"]);
    assert_eq!(
        REASON_CALLS.with(|calls| calls.borrow().clone()),
        ["loaded:Initial", "initializing:Initial"]
    );
    // The initializing hook's route, then the declared tool's OnEnable.
    assert_eq!(*requests.borrow(), ["test", "fixture.tool"]);
    assert!(crate::EditorContext::current().is_err());
}

#[test]
fn a_linked_session_dispatches_operations_until_it_shuts_down() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    REASON_CALLS.with(|calls| calls.borrow_mut().clear());
    let requests = Rc::new(RefCell::new(Vec::new()));
    let linked = LinkedEditorSession::default();
    let chosen = plugins(&[PLUGIN]);
    linked
        .initialize(&chosen, None, &Value::Null, CodeLoadReason::Initial, host(&requests))
        .unwrap();
    let error = linked
        .initialize(&chosen, None, &Value::Null, CodeLoadReason::Reload, host(&requests))
        .unwrap_err();
    assert!(matches!(error, LinkedEditorError::AlreadyInitialized), "{error}");

    assert_eq!(linked.call("hasCommand", &json!("fixture.next")).unwrap(), true);
    let selection = json!({"kind": "selectionChanged", "previous": [], "current": ["node"]});
    assert_eq!(linked.call("event", &selection).unwrap(), json!([]));
    assert_eq!(CALLS.lock().unwrap().last().unwrap(), "selection");

    assert_eq!(linked.shutdown(CodeUnloadReason::Reload), json!([]));
    assert!(!linked.is_running());
    let error = linked.call("event", &selection).unwrap_err();
    assert!(matches!(error, LinkedEditorError::NotRunning), "{error}");
    assert_eq!(linked.shutdown(CodeUnloadReason::Shutdown), json!([]));

    CALLS.lock().unwrap().clear();
    linked
        .initialize(&chosen, None, &Value::Null, CodeLoadReason::Reload, host(&requests))
        .unwrap();
    assert_eq!(*CALLS.lock().unwrap(), ["first", "loaded", "linked"]);
    assert_eq!(linked.shutdown(CodeUnloadReason::Shutdown), json!([]));
    assert_eq!(
        REASON_CALLS.with(|calls| calls.borrow().clone()),
        [
            "loaded:Initial",
            "initializing:Initial",
            "deinitializing:Reload",
            "unloading:Reload",
            "loaded:Reload",
            "initializing:Reload",
            "deinitializing:Shutdown",
            "unloading:Shutdown",
        ]
    );
}

#[test]
fn a_malformed_window_state_leaves_the_linked_session_stopped() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    let requests = Rc::new(RefCell::new(Vec::new()));
    let linked = LinkedEditorSession::default();
    let error = linked
        .initialize(
            &plugins(&[PLUGIN]),
            None,
            &json!({"windows": false}),
            CodeLoadReason::Initial,
            host(&requests),
        )
        .unwrap_err();
    assert!(
        matches!(
            error,
            LinkedEditorError::EditorSession(EditorSessionError::SavedWindow(SavedWindowError::DecodeState(_)))
        ),
        "{error}"
    );
    assert!(!linked.is_running());
    assert!(CALLS.lock().unwrap().is_empty());
}

#[test]
fn a_linked_session_runs_only_the_plugins_it_starts_with() {
    let _gate = TEST_GATE.lock().unwrap();
    CALLS.lock().unwrap().clear();
    assert!(LinkedEditorSession::default().plugins().contains(PLUGIN));
    let requests = Rc::new(RefCell::new(Vec::new()));
    let linked = LinkedEditorSession::default();
    let other = plugins(&["another_package_editor"]);

    let failures = linked
        .initialize(&other, None, &Value::Null, CodeLoadReason::Initial, host(&requests))
        .unwrap();
    assert_eq!(failures, json!([]));
    assert!(CALLS.lock().unwrap().is_empty(), "no hook of {PLUGIN} ran");
    assert!(requests.borrow().is_empty(), "no tool of {PLUGIN} enabled");
    assert_eq!(linked.call("hasTool", &json!("fixture.paint")).unwrap(), false);
    assert_eq!(linked.call("hasCommand", &json!("fixture.next")).unwrap(), false);
    assert_eq!(linked.shutdown(CodeUnloadReason::Shutdown), json!([]));
    assert!(requests.borrow().is_empty(), "no tool of {PLUGIN} disabled");
}

#[test]
fn linked_declarations_cover_only_the_chosen_plugins() {
    let none = LinkedEditorSession::default()
        .declarations(&plugins(&["another_package_editor"]))
        .unwrap();
    for (key, value) in none.as_object().unwrap() {
        if let Some(entries) = value.as_array() {
            assert!(entries.is_empty(), "{key} lists {value}");
        }
    }
    let own = LinkedEditorSession::default()
        .declarations(&plugins(&[PLUGIN]))
        .unwrap();
    assert!(
        own["tools"]
            .as_array()
            .unwrap()
            .iter()
            .any(|tool| tool["id"] == "fixture.paint")
    );
    // Linked crates are package editors: a project's component editor or
    // field drawer for the same target replaces theirs.
    for kind in ["componentEditors", "fieldDrawers"] {
        let entries = own[kind].as_array().unwrap();
        assert!(!entries.is_empty(), "{kind}");
        assert!(
            entries.iter().all(|entry| entry["level"] == "package"),
            "{kind}: {entries:?}"
        );
    }
}

#[acacia_script_host::export::linkme::distributed_slice(crate::__private::EDITOR_PACKAGE_ASSETS)]
#[linkme(crate = acacia_script_host::export::linkme)]
static PANEL_DOCUMENT: crate::__private::PackageAsset = crate::__private::PackageAsset {
    plugin: PLUGIN,
    package: "fixture-package",
    path: "ui/panel.html",
    bytes: b"compiled panel",
};

#[test]
fn only_the_chosen_plugins_package_assets_resolve() {
    let uri = "package://fixture-package/ui/panel.html";
    let linked = LinkedEditorSession::default();
    let chosen = plugins(&[PLUGIN]);
    assert_eq!(linked.package_asset(&chosen, uri).unwrap(), b"compiled panel");
    for missing in [
        "package://fixture-package/ui/other.html",
        "package://another-package/ui/panel.html",
    ] {
        assert!(
            matches!(
                linked.package_asset(&chosen, missing),
                Err(PackageAssetError::NotEmbedded { .. })
            ),
            "{missing}"
        );
    }
    assert!(matches!(
        linked.package_asset(&chosen, "ui/panel.html"),
        Err(PackageAssetError::InvalidUri { .. })
    ));
    for others in [plugins(&[]), plugins(&["another_package_editor"])] {
        let error = linked.package_asset(&others, uri).unwrap_err();
        assert!(matches!(error, PackageAssetError::NotEmbedded { .. }), "{error}");
    }
}
