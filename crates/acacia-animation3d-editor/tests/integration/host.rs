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
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_INSPECT),
    );
    assert!(reading.is_success(), "{reading:?}");
    assert_eq!(
        serde_json::to_value(reading.value.unwrap()).unwrap(),
        serde_json::json!({"status": "none"})
    );
    let preview = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_OPEN_PREVIEW),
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
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_STEP_PREVIEW),
    );
    assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

#[test]
fn play_preview_state_refuses_a_channel_or_state_its_target_cannot_hold() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let play = |channel: u64, state: u64| {
        EditorHostRequest::new(api::EDITOR_SESSION_ANIMATION_PLAY_PREVIEW_STATE)
            .with_argument("channel", channel.into())
            .with_argument("state", state.into())
    };
    for (request, argument) in [
        (play(u64::from(u32::MAX) + 1, 0), "channel"),
        (play(0, u64::from(u16::MAX) + 1), "state"),
    ] {
        let response = host.dispatch(&mut session, request);
        let error = response
            .error
            .unwrap_or_else(|| panic!("the route took a '{argument}' its target cannot hold"));
        assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments, "{}", error.message);
        assert!(error.message.contains(&format!("'{argument}'")), "{}", error.message);
    }
    // The largest channel and state reach the preview, which is not open.
    let response = host.dispatch(&mut session, play(u64::from(u32::MAX), u64::from(u16::MAX)));
    assert!(response.is_success(), "{response:?}");
    let value = serde_json::to_value(response.value.unwrap()).unwrap();
    assert_eq!(value["status"], "refused");
    assert_eq!(value["reason"], "no_preview");
}
