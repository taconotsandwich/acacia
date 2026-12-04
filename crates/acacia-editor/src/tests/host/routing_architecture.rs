use super::*;

#[test]
fn application_backend_routes_report_missing_backend() {
    let mut host = EditorFixture::new();

    for (request, expected) in [
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.EnterPlayMode"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.PausePlayMode"),
            "No active play session",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.StepFrame"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.ExitPlayMode"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.PlayStateSnapshot"),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.SendCommand")
                .with_argument("script", "Game".into())
                .with_argument("value", "go".into()),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.SendInput").with_argument(
                "keys",
                EditorHostValue::List(vec![EditorHostValue::String("ArrowRight".to_string())]),
            ),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.SendPointer")
                .with_argument("x", EditorHostValue::F64(16.0))
                .with_argument("y", EditorHostValue::F64(24.0)),
            "No play backend is installed",
        ),
        (
            EditorHostRequest::new("Acacia.Editor.EditorApplication.RenderFrame")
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
        EditorHostRequest::new("Acacia.Editor.World.Selection.Set").with_argument(
            "nodes",
            EditorHostValue::List(vec![
                EditorHostValue::String("node-a".to_string()),
                EditorHostValue::String("node-b".to_string()),
            ]),
        ),
    );
    assert!(set.is_success(), "selection set failed: {set:?}");

    let active = host.dispatch(EditorHostRequest::new("Acacia.Editor.World.Selection.Active"));
    assert_eq!(active.value.as_ref().unwrap().as_str(), Some("node-a"));

    let selected = host.dispatch(EditorHostRequest::new("Acacia.Editor.World.Selection.Nodes"));
    assert_eq!(
        selected.value.unwrap(),
        EditorHostValue::List(vec![
            EditorHostValue::String("node-a".to_string()),
            EditorHostValue::String("node-b".to_string()),
        ])
    );

    let clear = host.dispatch(EditorHostRequest::new("Acacia.Editor.World.Selection.Clear"));
    assert!(clear.is_success(), "selection clear failed: {clear:?}");
    let active = host.dispatch(EditorHostRequest::new("Acacia.Editor.World.Selection.Active"));
    assert_eq!(active.value, Some(EditorHostValue::Null));
}
