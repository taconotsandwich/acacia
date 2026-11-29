use acacia_editor::{host::EditorHost, session::EditorSession};
use acacia_editor_protocol::{
    EditorHostErrorKind, EditorHostRequest, EditorHostValue, routes::route_spec,
};
use acacia_graph_editor::routes::api;
use acacia_graph_editor::session::GraphEditing;

#[test]
fn the_linked_graph_query_agrees_with_session_dispatch_without_a_graph() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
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

#[test]
fn shader_graph_compile_route_accepts_graph_color_vector_args() {
    crate::initialize_editor_registry();
    fn numbers(values: [f64; 4]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }
    let host = EditorHost::new();
    let mut session = EditorSession::new();
    let request = EditorHostRequest::new(api::AUTHORING_SHADER_GRAPH_COMPILE)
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
    let snapshot = host.answer_query(&session.snapshot(), spec.binding.host().unwrap(), &request);
    let response = host.dispatch(&mut session, request);
    assert!(response.is_success(), "{response:?}");
    assert_eq!(snapshot, response);
}

#[cfg(feature = "schemas")]
#[test]
fn executable_graph_schemas_follow_extension_install_reload_and_shutdown() {
    crate::initialize_editor_registry();
    use acacia_editor_host::editor_services::fixture::{
        install_linked_editors, services_for_session,
    };

    let project = tempfile::tempdir().unwrap();
    std::fs::write(
        project.path().join("acacia.toml"),
        "[project]\nname = \"graph-extensions\"\n[engine.packages]\nenabled = []\n",
    )
    .unwrap();
    let services = services_for_session(EditorSession::new());
    let has_shader = || {
        services
            .session()
            .borrow()
            .graphs()
            .graph_templates()
            .iter()
            .any(|template| template.key == "acacia.shader.template.unlit")
    };
    assert!(!has_shader());
    install_linked_editors(&services, project.path(), &["acacia_graph_editor"]);
    assert!(has_shader());
    install_linked_editors(&services, project.path(), &["acacia_graph_editor"]);
    assert!(has_shader());
    install_linked_editors(&services, project.path(), &[]);
    assert!(!has_shader());
    install_linked_editors(&services, project.path(), &["acacia_graph_editor"]);
    assert!(has_shader());
    services.shutdown_with_host();
    assert!(!has_shader());
}
