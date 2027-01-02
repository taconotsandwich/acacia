use acacia_editor_protocol::routes::api;
use acacia_test::ProjectTestWorker;
use acacia_test::{TestHost, TestOptions, TestSessionRequest, TestSessionResponse};
use serde_json::json;

use super::*;

fn project() -> tempfile::TempDir {
    crate::initialize_editor_registry();
    let root = tempfile::tempdir().unwrap();
    crate::test_support::write_test_manifest(root.path(), &["acacia-script-rs"], "");
    EditorSession::create_project(root.path().join("fixture"), None).unwrap();
    root
}

#[test]
fn authoring_routes_mutate_undo_and_save_only_the_copied_project() {
    let root = project();
    let host = EditorTestHost::open(root.path(), "fixture", None).unwrap();
    let invoke = host.native_callback();
    let nodes = invoke(api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES, json!({})).unwrap();
    let id = nodes[0]["node"].as_str().unwrap();
    let original = nodes[0]["name"].clone();
    invoke(
        api::EDITOR_SESSION_WORLD_NODES_RENAME,
        json!({"node":id,"name":"Edited by test"}),
    )
    .unwrap();
    assert_eq!(
        invoke(api::EDITOR_SESSION_WORLD_NODES_GET_NODE, json!({"node":id})).unwrap()["name"],
        "Edited by test"
    );
    invoke(api::EDITOR_SESSION_UNDO_UNDO, json!({})).unwrap();
    assert_eq!(
        invoke(api::EDITOR_SESSION_WORLD_NODES_GET_NODE, json!({"node":id})).unwrap()["name"],
        original
    );
    invoke(api::EDITOR_SESSION_UNDO_REDO, json!({})).unwrap();
    invoke(api::EDITOR_SESSION_APPLICATION_SAVE_ALL, json!({})).unwrap();
    let copied = PathBuf::from(host.session.borrow().project_path());
    assert_ne!(copied, root.path().join("fixture"));
    assert_eq!(
        EditorSession::open_project(&copied, None).unwrap().0.snapshot().nodes[0].name,
        "Edited by test"
    );
    assert_eq!(
        EditorSession::open_project(root.path().join("fixture"), None)
            .unwrap()
            .0
            .snapshot()
            .nodes[0]
            .name,
        original.as_str().unwrap()
    );
    drop(invoke);
    drop(host);
    assert!(!copied.exists());
}

#[test]
fn cached_managed_transport_response_does_not_repeat_the_mutation() {
    let root = project();
    let host = EditorTestHost::open(root.path(), "fixture", None).unwrap();
    let initial = host.session.borrow().snapshot().nodes.len();
    let request = serde_json::to_vec(&json!({"api":api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE,
        "arguments":{"options":{"name":"Created once","dimension":"general"}}}))
    .unwrap();
    // SAFETY: request stays readable for its full length. The null output
    // has zero capacity and only queries the response length.
    let required = unsafe { dispatch_managed(request.as_ptr(), request.len() as i32, std::ptr::null_mut(), 0) };
    assert!(required > 0);
    for _ in 0..2 {
        let mut bytes = vec![0; required as usize];
        assert_eq!(
            // SAFETY: The null request reuses the cached response, and bytes
            // provides a separate writable buffer of the advertised capacity.
            unsafe { dispatch_managed(std::ptr::null(), 0, bytes.as_mut_ptr(), required) },
            required
        );
        let response: EditorHostResponse = serde_json::from_slice(&bytes).unwrap();
        assert!(response.is_success(), "{response:?}");
    }
    assert_eq!(host.session.borrow().snapshot().nodes.len(), initial + 1);
}

#[test]
fn folder_validation_and_shell_capabilities_fail_explicitly() {
    let root = project();
    assert!(validate_fixture(root.path(), "").is_err());
    assert!(validate_fixture(root.path(), "test-project.acaprj").is_err());
    let outside = tempfile::tempdir().unwrap();
    assert!(validate_fixture(root.path(), outside.path().to_str().unwrap()).is_err());
    let host = EditorTestHost::open(root.path(), "fixture", None).unwrap();
    let failure = host.native_callback()(api::PROJECT_SCRIPTS_BUILD, json!({})).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Capability);
    assert!(host.session.borrow().jobs().is_empty());
    let failure = host.native_callback()(api::EDITOR_SESSION_APPLICATION_ENTER_PLAY_MODE, json!({})).unwrap_err();
    assert_eq!(failure.kind, FailureKind::Capability);
}

#[test]
fn authoring_host_installs_typed_component_metadata_for_real_inspector_mutations() {
    let root = project();
    let host = EditorTestHost::open(root.path(), "fixture", None).unwrap();
    let invoke = host.native_callback();
    let nodes = invoke(api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES, json!({})).unwrap();
    let id = nodes[0]["node"].as_str().unwrap();
    invoke(
        api::EDITOR_SESSION_INSPECTOR_ATTACH_COMPONENT,
        json!({"node":id, "componentType":"acacia.core.Disabled"}),
    )
    .unwrap();
    let schemas = invoke(api::EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS, json!({"node":id})).unwrap();
    assert!(
        schemas
            .as_array()
            .unwrap()
            .iter()
            .any(|schema| schema["componentType"]["stableId"] == "acacia.core.Disabled")
    );
    invoke(api::EDITOR_SESSION_UNDO_UNDO, json!({})).unwrap();
    let restored = invoke(api::EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS, json!({"node":id})).unwrap();
    assert!(
        !restored
            .as_array()
            .unwrap()
            .iter()
            .any(|schema| schema["componentType"]["stableId"] == "acacia.core.Disabled")
    );
}

#[test]
fn missing_authoring_viewport_and_gameplay_capabilities_reject_before_start() {
    use acacia_editor_play::PlayModeBackend;
    let root = project();
    for (presentation, requires) in [
        (acacia_test::TestPresentation::Offscreen, Vec::new()),
        (acacia_test::TestPresentation::Windowed, Vec::new()),
        (acacia_test::TestPresentation::Headless, vec!["input".into()]),
        (acacia_test::TestPresentation::Headless, vec!["ui".into()]),
    ] {
        let mut backend = crate::RuntimePlayBackend::new(&[]);
        let response = backend
            .test_session(TestSessionRequest::Start {
                project_root: root.path().into(),
                id: "unused".into(),
                options: Box::new(
                    TestOptions::default()
                        .with_host(TestHost::Editor)
                        .with_fixture("fixture")
                        .with_presentation(presentation)
                        .with_requires(requires),
                ),
                artifact_root: root.path().join("artifacts"),
                user_root: root.path().join("user"),
                update_baselines: false,
                import_worker: None,
            })
            .unwrap();
        let TestSessionResponse::Rejected { failure } = response else {
            panic!("expected capability rejection")
        };
        assert_eq!(failure.kind, FailureKind::Capability);
        assert!(!backend.is_active());
        assert!(backend.test_session.is_none());
        MANAGED_HOST.with(|host| assert!(host.borrow().is_none()));
    }
}

#[path = "editor_lifecycle.rs"]
mod lifecycle;

#[test]
fn the_editor_session_starts_the_import_worker_the_host_named() {
    let root = project();
    let worker = root.path().join("no-such-dir").join("acacia-import-worker");
    let error = match EditorTestHost::open(root.path(), "fixture", Some(&worker)) {
        Ok(_) => panic!("a worker that does not exist cannot start the editor's import service"),
        Err(error) => error,
    };
    assert!(
        error.message.contains(worker.to_str().unwrap()),
        "the open must try the host's worker, not a fallback: {}",
        error.message
    );
}

#[test]
fn validate_fixture_rejects_project_outside_root() {
    let parent = tempfile::tempdir().unwrap();
    let root = parent.path().join("root");
    std::fs::create_dir_all(&root).unwrap();
    let outside = parent.path().join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    crate::test_support::write_test_manifest(&outside, &[], "");

    let error = crate::testing::editor::validate_fixture(&root, "../outside").unwrap_err();
    assert!(error.message.contains("inside the test project"), "{}", error.message);
}
