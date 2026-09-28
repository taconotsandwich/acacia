use super::*;

#[test]
fn inspector_schema_values_are_split_from_route_dispatch() {
    let route_src = include_str!("../../host/routes/inspection.rs");
    let args_src = include_str!("../../host/routes/inspection/args.rs");
    let components_src = include_str!("../../host/routes/inspection/components.rs");
    let queries_src = include_str!("../../host/routes/inspection/queries.rs");
    let registry_src = include_str!("../../host/routes/inspection/registry.rs");
    let schema_src = include_str!("../../host/routes/inspection/schema.rs");
    let schema_value_src = include_str!("../../host/routes/inspection/schema/value.rs");
    let scripts_src = include_str!("../../host/routes/inspection/scripts.rs");
    let values_src = include_str!("../../host/routes/inspection/values.rs");

    assert!(
        route_src.contains("#[path = \"inspection/args.rs\"]\nmod args;"),
        "inspection routes must keep request argument parsing in a focused submodule"
    );
    assert!(
        route_src.contains("#[path = \"inspection/components.rs\"]\nmod components;"),
        "inspection routes must keep component lifecycle routes in a focused submodule"
    );
    assert!(
        route_src.contains("#[path = \"inspection/registry.rs\"]\nmod registry;"),
        "inspection routes must keep editor registry behavior in a focused submodule"
    );
    assert!(
        route_src.contains("#[path = \"inspection/schema.rs\"]\nmod schema;"),
        "inspection routes must keep schema/value conversion in a focused submodule"
    );
    assert!(
        route_src.contains("#[path = \"inspection/scripts.rs\"]\nmod scripts;"),
        "inspection routes must keep script inspector shaping in a focused submodule"
    );
    assert!(
        route_src.contains("#[path = \"inspection/values.rs\"]\nmod values;"),
        "inspection routes must keep property value routes in a focused submodule"
    );
    for helper in ["component_schema_value", "property_schema_value"] {
        assert!(
            schema_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection schema module must own `{helper}`"
        );
        assert!(
            !route_src.contains(&format!("fn {helper}(")),
            "inspection route dispatch must not own schema helper `{helper}`"
        );
    }
    assert!(
        schema_src.contains("#[path = \"schema/value.rs\"]\nmod value;"),
        "inspection schema module must split property value conversion into a focused submodule"
    );
    for helper in [
        "property_reference_value",
        "property_value_for_field",
        "property_value_to_edit_string",
        "property_value_to_reference_type",
    ] {
        assert!(
            schema_src.contains(helper),
            "inspection schema module must re-export `{helper}` for route users"
        );
    }
    for helper in ["property_value_for_field", "property_value_to_edit_string"] {
        assert!(
            schema_value_src.contains(&format!("fn {helper}(")),
            "inspection schema value module must own `{helper}`"
        );
        assert!(
            !schema_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection schema module must not own value helper `{helper}`"
        );
    }
    for helper in [
        "inspector_component_schemas_route",
        "inspector_attachable_components_route",
        "inspector_attach_component_route",
        "inspector_remove_component_route",
        "inspector_component_name_arg",
    ] {
        assert!(
            components_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection components module must own `{helper}`"
        );
        assert!(
            !route_src.contains(&format!("fn {helper}(")),
            "inspection route dispatch must not own component lifecycle helper `{helper}`"
        );
    }
    for helper in [
        "inspector_array_edit_route",
        "inspector_set_value_route",
        "inspector_reset_component_route",
        "inspector_revert_property_route",
        "inspector_revert_all_route",
    ] {
        assert!(
            values_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection values module must own `{helper}`"
        );
        assert!(
            !route_src.contains(&format!("fn {helper}(")),
            "inspection route dispatch must not own property value helper `{helper}`"
        );
    }
    // The property value read is served from a published snapshot, so it lives
    // with the other snapshot queries rather than with the session-bound value
    // mutations.
    assert!(
        queries_src.contains("pub(in crate::host) fn inspector_get_value("),
        "inspection queries module must own the snapshot-served `inspector_get_value`"
    );
    for module_src in [values_src, route_src] {
        assert!(
            !module_src.contains("fn inspector_get_value_route("),
            "the inspector value read must not move back onto the session route path"
        );
    }
    for helper in [
        "script_name_arg",
        "node_scripts_value",
        "inspector_attachable_scripts_route",
        "inspector_attach_script_route",
        "inspector_detach_script_route",
        "inspector_set_section_enabled_route",
    ] {
        assert!(
            scripts_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection script module must own `{helper}`"
        );
        assert!(
            !route_src.contains(&format!("fn {helper}(")),
            "inspection route dispatch must not own script helper `{helper}`"
        );
    }
    for helper in [
        "node_targets_arg",
        "component_type_arg",
        "property_path_arg",
        "inspector_editor_descriptor_arg",
    ] {
        assert!(
            args_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection args module must own `{helper}`"
        );
        assert!(
            !route_src.contains(&format!("fn {helper}(")),
            "inspection route dispatch must not own argument helper `{helper}`"
        );
    }
    for helper in [
        "register_inspector_editor_route",
        "registered_inspector_editors_route",
    ] {
        assert!(
            registry_src.contains(&format!("pub(super) fn {helper}(")),
            "inspection registry module must own `{helper}`"
        );
        assert!(
            !route_src.contains(&format!("fn {helper}(")),
            "inspection route dispatch must not own registry helper `{helper}`"
        );
    }
}

#[test]
fn world_transform_routes_are_split_from_world_dispatch() {
    let world_src = include_str!("../../host/routes/world.rs");
    let inspector_src = include_str!("../../host/routes/world/inspector.rs");
    let node_assets_src = include_str!("../../host/routes/world/node_assets.rs");
    let selection_src = include_str!("../../host/routes/world/selection.rs");
    let transforms_src = include_str!("../../host/routes/world/transforms.rs");

    assert!(
        world_src.contains("#[path = \"world/inspector.rs\"]\nmod inspector;"),
        "world routes must keep inspector writes in a focused submodule"
    );
    assert!(
        world_src.contains("#[path = \"world/node_assets.rs\"]\nmod node_assets;"),
        "world routes must keep node-asset behavior in a focused submodule"
    );
    assert!(
        world_src.contains("#[path = \"world/selection.rs\"]\nmod selection;"),
        "world routes must keep selection behavior in a focused submodule"
    );
    assert!(
        world_src.contains("#[path = \"world/transforms.rs\"]\nmod transforms;"),
        "world routes must keep transform read/write behavior in a focused submodule"
    );
    for helper in ["set_component_field_route", "set_script_field_route"] {
        assert!(
            inspector_src.contains(&format!("pub(super) fn {helper}(")),
            "world inspector module must own `{helper}`"
        );
        assert!(
            !world_src.contains(&format!("fn {helper}(")),
            "world route dispatch must not own inspector helper `{helper}`"
        );
    }
    for helper in ["node_asset_instantiate_route", "node_asset_create_route"] {
        assert!(
            node_assets_src.contains(&format!("pub(super) fn {helper}(")),
            "world node-asset module must own `{helper}`"
        );
        assert!(
            !world_src.contains(&format!("fn {helper}(")),
            "world route dispatch must not own node-asset helper `{helper}`"
        );
    }
    for helper in [
        "selection_nodes_route",
        "selection_active_route",
        "set_selection_route",
        "clear_selection_route",
    ] {
        assert!(
            selection_src.contains(&format!("pub(super) fn {helper}(")),
            "world selection module must own `{helper}`"
        );
        assert!(
            !world_src.contains(&format!("fn {helper}(")),
            "world route dispatch must not own selection helper `{helper}`"
        );
    }
    for helper in [
        "node_transform_2d_route",
        "node_transform_3d_route",
        "set_node_transform_2d_route",
        "set_node_transform_3d_route",
    ] {
        assert!(
            transforms_src.contains(&format!("pub(super) fn {helper}(")),
            "world transform module must own `{helper}`"
        );
        assert!(
            !world_src.contains(&format!("fn {helper}(")),
            "world route dispatch must not own transform helper `{helper}`"
        );
    }
}

#[test]
fn application_play_routes_are_split_from_application_dispatch() {
    let application_src = include_str!("../../host/routes/application.rs");
    let play_src = include_str!("../../host/routes/application/play.rs");

    assert!(
        application_src.contains("#[path = \"application/play.rs\"]\nmod play_routes;"),
        "application routes must keep play/backend behavior in a focused submodule"
    );
    for helper in [
        "enter",
        "pause",
        "step",
        "exit",
        "snapshot",
        "send_command",
        "send_input",
        "send_pointer",
        "render_frame",
    ] {
        assert!(
            play_src.contains(&format!("pub(super) fn {helper}(")),
            "application play module must own `{helper}`"
        );
        assert!(
            !application_src.contains(&format!("fn {helper}(")),
            "application dispatch must not own play helper `{helper}`"
        );
    }
}

#[test]
fn build_script_routes_are_split_from_build_dispatch() {
    let build_src = include_str!("../../host/routes/build.rs");
    let scripts_src = include_str!("../../host/routes/build/scripts.rs");

    assert!(
        build_src.contains("#[path = \"build/scripts.rs\"]\nmod scripts;"),
        "build routes must keep script build/reload behavior in a focused submodule"
    );
    for helper in [
        "scripting_reload_state_route",
        "set_script_change_policy_route",
        "reload_scripts_route",
        "build_scripts_route",
        "lock_script_reload_route",
        "unlock_script_reload_route",
    ] {
        assert!(
            scripts_src.contains(&format!("pub(super) fn {helper}(")),
            "build scripts module must own `{helper}`"
        );
        assert!(
            !build_src.contains(&format!("fn {helper}(")),
            "build route dispatch must not own script helper `{helper}`"
        );
    }
}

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
fn render_frame_rejects_removed_output_alias() {
    let mut host = EditorFixture::new();
    host.session
        .install_play_backend(LogPlayBackend::new(Vec::new()))
        .unwrap();
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.EditorApplication.RenderFrame")
            .with_argument("output", "frame.png".into()),
    );
    let error = response.error.expect("output alias must be rejected");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("'output'"));
}

#[test]
fn json_dispatch_rejects_versioned_requests() {
    let mut host = EditorFixture::new();
    let response = host.dispatch_json(
        r#"{"protocolVersion":1,"api":"Acacia.Editor.Headless.Snapshot","arguments":{}}"#,
    );
    let response = acacia_editor_protocol::decode_response(&response).unwrap();
    let error = response.error.expect("protocol mismatch must be rejected");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("unknown field"));
}

#[test]
fn host_selection_routes_round_trip_multi_selection() {
    let mut state = EditorState::default();
    state.set_nodes(vec![
        Node::new("node-a", "Node A"),
        Node::new("node-b", "Node B"),
    ]);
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

    let active = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.World.Selection.Active",
    ));
    assert_eq!(active.value.as_ref().unwrap().as_str(), Some("node-a"));

    let selected = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.World.Selection.Nodes",
    ));
    assert_eq!(
        selected.value.unwrap(),
        EditorHostValue::List(vec![
            EditorHostValue::String("node-a".to_string()),
            EditorHostValue::String("node-b".to_string()),
        ])
    );

    let clear = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.World.Selection.Clear",
    ));
    assert!(clear.is_success(), "selection clear failed: {clear:?}");
    let active = host.dispatch(EditorHostRequest::new(
        "Acacia.Editor.World.Selection.Active",
    ));
    assert_eq!(active.value, Some(EditorHostValue::Null));
}
