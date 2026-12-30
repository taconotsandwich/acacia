use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostValue, routes::route_spec};
use acacia_graph_editor::routes::api;

#[path = "host_ext.rs"]
pub(crate) mod ext;
#[path = "host_live.rs"]
pub(crate) mod live;
#[path = "host_preview.rs"]
pub(crate) mod preview;

#[test]
fn the_linked_graph_query_agrees_with_session_dispatch_without_a_graph() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let request = EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SNAPSHOT);
    let spec = route_spec(&request.api).unwrap();
    let snapshot = host.answer_query(&session.snapshot(), spec.route, &request);
    let dispatch = host.dispatch_spec_through_session(&mut session, spec, &request);
    assert_eq!(snapshot, dispatch);
    assert!(snapshot.is_success(), "{snapshot:?}");
    assert_eq!(snapshot.value, Some(EditorHostValue::Null));
}

#[test]
fn graph_commands_reach_the_linked_handler_and_keep_argument_validation() {
    crate::initialize_editor_registry();
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let close = host.dispatch(&mut session, EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_CLOSE));
    assert!(close.is_success(), "{close:?}");
    let open = host.dispatch(&mut session, EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_OPEN));
    assert_eq!(open.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    let live = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_LIVE_STATE),
    );
    assert!(live.is_success(), "{live:?}");
    let set_target = host.dispatch(
        &mut session,
        EditorHostRequest::new(api::EDITOR_SESSION_GRAPH_SET_DEBUG_TARGET)
            .with_argument("entity", EditorHostValue::String("not-a-uuid".to_owned())),
    );
    assert_eq!(set_target.error.unwrap().kind, EditorHostErrorKind::Validation);
}

#[test]
fn shader_graph_compile_route_accepts_graph_color_vector_args() {
    crate::initialize_editor_registry();
    fn numbers(values: [f64; 4]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let request = EditorHostRequest::new(api::EDITOR_SESSION_SHADER_GRAPH_COMPILE)
        .with_argument(
            "nodes",
            EditorHostValue::List(vec![acacia_editor::host::object([
                ("id", EditorHostValue::F64(1.0)),
                ("kind", "color".into()),
                ("value", numbers([0.2, 0.4, 0.6, 1.0])),
            ])]),
        )
        .with_argument("output", EditorHostValue::F64(1.0));
    let spec = route_spec(&request.api).unwrap();
    let snapshot = host.answer_query(&session.snapshot(), spec.route, &request);
    let response = host.dispatch(&mut session, request);
    assert!(response.is_success(), "{response:?}");
    assert_eq!(snapshot, response);
}
