use acacia_animation3d_editor::routes::api;
use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest};

#[test]
fn the_linked_handler_reads_an_empty_session_and_refuses_preview_without_a_graph() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let reading = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::AUTHORING_ANIMATION_INSPECT),
    );
    assert!(reading.is_success(), "{reading:?}");
    assert_eq!(
        serde_json::to_value(reading.value.unwrap()).unwrap(),
        serde_json::json!({"status": "none"})
    );
    let preview = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::AUTHORING_ANIMATION_OPEN_PREVIEW),
    );
    assert!(preview.is_success(), "{preview:?}");
    let value = serde_json::to_value(preview.value.unwrap()).unwrap();
    assert_eq!(value["status"], "refused");
    assert_eq!(value["reason"], "no_graph_open");
}

#[test]
fn package_routes_keep_registry_argument_validation_before_dispatch() {
    crate::initialize_editor_registry();
    let response = EditorHost::new().dispatch(
        &mut EditorSession::new(),
        EditorHostRequest::new(api::AUTHORING_ANIMATION_STEP_PREVIEW),
    );
    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}
