use super::*;

#[test]
fn application_backend_routes_report_missing_backend() {
    let mut host = EditorFixture::new();

    for (request, expected) in [
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.EnterPlayMode"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.PausePlayMode"),
            "No active play session",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.StepFrame"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.ExitPlayMode"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.PlayStateSnapshot"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.SendCommand")
                .with_argument("script", "Game".into())
                .with_argument("value", "go".into()),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.SendInput").with_argument(
                "keys",
                EditorHostValue::List(vec![EditorHostValue::String("ArrowRight".to_string())]),
            ),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.SendPointer")
                .with_argument("x", EditorHostValue::F64(16.0))
                .with_argument("y", EditorHostValue::F64(24.0)),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.Session.Application.RenderFrame")
                .with_argument("path", "frame.png".into()),
            "No play backend is installed",
        ),
    ] {
        let response = host.dispatch(request);
        let error = response.error.expect("missing backend must be an error");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(
            error.message.contains(expected),
            "expected '{expected}', got '{}'",
            error.message
        );
    }
}

#[test]
fn host_selection_routes_round_trip_multi_selection() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-a", "Node A"), Node::new("node-b", "Node B")]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));

    let set = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Selection.Set").with_argument(
            "nodes",
            EditorHostValue::List(vec![
                EditorHostValue::String("node-a".to_string()),
                EditorHostValue::String("node-b".to_string()),
            ]),
        ),
    );
    assert!(set.is_success(), "selection set failed: {set:?}");

    let active = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Selection.Active"));
    assert_eq!(active.value.as_ref().unwrap().as_str(), Some("node-a"));

    let selected = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Selection.Nodes"));
    assert_eq!(
        selected.value.unwrap(),
        EditorHostValue::List(vec![
            EditorHostValue::String("node-a".to_string()),
            EditorHostValue::String("node-b".to_string()),
        ])
    );

    let clear = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Selection.Clear"));
    assert!(clear.is_success(), "selection clear failed: {clear:?}");
    let active = host.dispatch(EditorHostRequest::new("Acacia.Editor.Session.Selection.Active"));
    assert_eq!(active.value, Some(EditorHostValue::Null));
}

/// The host holds no state of its own: it is zero-sized, every dispatch entry
/// point borrows it shared, and a command sent through one host is seen by a
/// query sent through another over the same session.
#[test]
fn editor_host_is_a_stateless_route_adapter() {
    assert_eq!(std::mem::size_of::<EditorHost>(), 0);
    let _: fn(&EditorHost, &mut EditorSession, EditorHostRequest) -> EditorHostResponse = EditorHost::dispatch;
    let _: fn(
        &EditorHost,
        &mut EditorSession,
        &acacia_editor_protocol::routes::RouteSpec,
        &EditorHostRequest,
    ) -> EditorHostResponse = EditorHost::dispatch_spec;
    let _: fn(&EditorHost, &mut EditorSession, &str) -> EditorHostResponse = EditorHost::dispatch_json_response;
    let _: fn(&EditorHost, &mut EditorSession, &str) -> String = EditorHost::dispatch_json;

    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-a", "Node A")]);
    let mut session = EditorSession::from_state(state);
    let set = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.Selection.Set").with_argument(
            "nodes",
            EditorHostValue::List(vec![EditorHostValue::String("node-a".to_string())]),
        ),
    );
    assert!(set.is_success(), "selection set failed: {set:?}");

    let active = EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.Selection.Active"),
    );
    assert_eq!(active.value.as_ref().unwrap().as_str(), Some("node-a"));
}

#[test]
fn send_input_and_pointer_validate_and_forward_string_or_list_arguments() {
    let backend = crate::test_play_backend::Backend::default();
    let inputs = backend.inputs();
    let mut session = crate::test_play_backend::session(backend);
    session.enter_play_mode().unwrap();
    let mut host = EditorFixture::with_session(session);

    let bad_keys = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Application.SendInput")
            .with_argument("keys", EditorHostValue::I64(42)),
    );
    let bad_keys_err = bad_keys.error.expect("non-string keys must be rejected");
    assert_eq!(bad_keys_err.kind, EditorHostErrorKind::InvalidArguments);

    let bad_buttons = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Application.SendPointer")
            .with_argument("x", EditorHostValue::F64(10.0))
            .with_argument("y", EditorHostValue::F64(20.0))
            .with_argument("buttons", EditorHostValue::Bool(true)),
    );
    let bad_buttons_err = bad_buttons.error.expect("non-string buttons must be rejected");
    assert_eq!(bad_buttons_err.kind, EditorHostErrorKind::InvalidArguments);

    let key_ok = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Application.SendInput")
            .with_argument("keys", EditorHostValue::String("Space".to_string())),
    );
    assert!(key_ok.is_success(), "SendInput failed: {key_ok:?}");

    let ptr_ok = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.Application.SendPointer")
            .with_argument("x", EditorHostValue::F64(10.0))
            .with_argument("y", EditorHostValue::F64(20.0))
            .with_argument(
                "buttons",
                EditorHostValue::List(vec![EditorHostValue::String("LeftButton".to_string())]),
            ),
    );
    assert!(ptr_ok.is_success(), "SendPointer failed: {ptr_ok:?}");

    assert_eq!(
        *inputs.lock().unwrap(),
        [
            crate::play::PlayInput::Keys(vec!["Space".to_string()]),
            crate::play::PlayInput::Pointer {
                x: 10.0,
                y: 20.0,
                buttons: vec!["LeftButton".to_string()],
            },
        ]
    );
}
