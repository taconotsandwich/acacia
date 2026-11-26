use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostValue, routes::route_spec,
};
use acacia_graph_editor::routes::api;

#[test]
fn the_linked_graph_query_agrees_with_session_dispatch_without_a_graph() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let request = EditorHostRequest::new(api::AUTHORING_GRAPH_SNAPSHOT);
    let spec = route_spec(&request.api).unwrap();
    let snapshot = host.answer_query(&session.snapshot(), spec.binding.host().unwrap(), &request);
    let dispatch = host.dispatch_spec_through_session(&mut session, spec, &request);
    assert_eq!(snapshot, dispatch);
    assert!(snapshot.is_success(), "{snapshot:?}");
    assert_eq!(snapshot.value, Some(EditorHostValue::Null));
}

#[test]
fn graph_commands_reach_the_linked_handler_and_keep_argument_validation() {
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let close = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::AUTHORING_GRAPH_CLOSE),
    );
    assert!(close.is_success(), "{close:?}");
    let open = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::AUTHORING_GRAPH_OPEN),
    );
    assert_eq!(
        open.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}
