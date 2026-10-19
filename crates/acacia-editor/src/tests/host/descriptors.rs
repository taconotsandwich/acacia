use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{
    api, route_count, route_spec, route_specs, RouteBinding, RouteKind, RouteRequirement,
};

use super::*;

#[test]
fn host_describes_one_registry_spec_for_agent_discovery() {
    let mut host = EditorFixture::new();
    let response = host.dispatch(
        EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
            .with_argument("api", api::ASSETS_EDITOR_ASSETS_IMPORT.into()),
    );

    assert!(response.is_success(), "{response:?}");
    let value = response.value.unwrap();
    assert_eq!(
        string_field(&value, "api"),
        api::ASSETS_EDITOR_ASSETS_IMPORT
    );
    assert_eq!(string_field(&value, "kind"), "command+value");
    let EditorHostValue::Object(fields) = &value else {
        panic!("route descriptor must be an object");
    };
    assert_eq!(
        fields.keys().map(String::as_str).collect::<BTreeSet<_>>(),
        BTreeSet::from([
            "api",
            "arguments",
            "description",
            "kind",
            "notes",
            "refresh",
            "requirements",
            "result",
            "surfaces",
        ])
    );
    let args = list_field(&value, "arguments");
    let path = args
        .iter()
        .find(|argument| string_field(argument, "name") == "path")
        .expect("path must be described");
    assert!(bool_field(path, "required"));
    assert_eq!(string_field(path, "type"), "string");
    assert!(args.iter().any(|argument| {
        string_field(argument, "name") == "force" && !bool_field(argument, "required")
    }));
    assert!(!fields.contains_key("routeId"));
    assert!(!fields.contains_key("schemaVersion"));
    assert!(!fields.contains_key("request"));
}

#[test]
fn describe_route_accepts_only_the_canonical_api_argument() {
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
            .with_argument("route", api::HEADLESS_SNAPSHOT.into()),
        EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
            .with_argument("api", api::HEADLESS_SNAPSHOT.into())
            .with_argument("route", api::HEADLESS_SNAPSHOT.into()),
    ] {
        let response = host.dispatch(request);
        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }

    let response = host.dispatch(
        EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
            .with_argument("api", api::HEADLESS_SNAPSHOT.into()),
    );
    assert!(response.is_success(), "{response:?}");

    let missing = host.dispatch(
        EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTE)
            .with_argument("api", "Acacia.Editor.Does.Not.Exist".into()),
    );
    assert_eq!(
        missing.error.unwrap().kind,
        EditorHostErrorKind::MissingRoute
    );
}

#[test]
fn registry_has_one_spec_per_route_and_expected_surface_distribution() {
    let specs = route_specs().collect::<Vec<_>>();
    assert_eq!(route_count(), 164);
    assert_eq!(specs.len(), 164);

    let apis = specs.iter().map(|spec| spec.api).collect::<BTreeSet<_>>();
    assert_eq!(apis.len(), specs.len());
    assert!(specs
        .iter()
        .all(|spec| std::ptr::eq(*spec, route_spec(spec.api).unwrap())));

    let host_only = specs
        .iter()
        .filter(|spec| matches!(spec.binding, RouteBinding::Host(_)))
        .count();
    let live_only = specs
        .iter()
        .filter(|spec| matches!(spec.binding, RouteBinding::Live(_)))
        .count();
    let overrides = specs
        .iter()
        .filter(|spec| matches!(spec.binding, RouteBinding::Override { .. }))
        .count();
    assert_eq!((host_only, live_only, overrides), (153, 9, 2));

    assert!(matches!(
        route_spec(api::BUILD_BUILD_SCRIPTS).unwrap().binding,
        RouteBinding::Override { .. }
    ));
    assert!(matches!(
        route_spec(api::SCRIPTING_RELOAD_SCRIPTS).unwrap().binding,
        RouteBinding::Override { .. }
    ));
}

#[test]
fn navigation_bake_describes_the_real_package_alternatives() {
    let spec = route_spec(api::AUTHORING_NAVIGATION_BAKE).unwrap();
    let [RouteRequirement::RuntimeBackend, RouteRequirement::AnyEnginePackage(packages)] =
        spec.requirements
    else {
        panic!("navigation bake must require a backend with either navigation package");
    };
    assert_eq!(*packages, ["acacia-navigation2d", "acacia-navigation3d"]);

    let descriptor = spec.descriptor();
    let [EditorHostValue::String(runtime), EditorHostValue::Object(requirement)] =
        list_field(&descriptor, "requirements")
    else {
        panic!("navigation requirements must describe the backend and package alternatives");
    };
    assert_eq!(runtime, "runtime-backend");
    let Some(EditorHostValue::List(packages)) = requirement.get("anyEnginePackage") else {
        panic!("any-package requirement must identify its package alternatives");
    };
    assert_eq!(
        packages,
        &vec!["acacia-navigation2d".into(), "acacia-navigation3d".into()]
    );
}

#[test]
fn input_descriptors_match_the_executable_single_or_list_contract() {
    for (api, argument_name) in [
        (api::EDITOR_APPLICATION_SEND_INPUT, "keys"),
        (api::EDITOR_APPLICATION_SEND_POINTER, "buttons"),
    ] {
        let spec = route_spec(api).unwrap();
        let argument = spec
            .arguments
            .iter()
            .find(|argument| argument.name == argument_name)
            .unwrap();
        assert_eq!(argument.ty, "string | list<string>");
    }
}

#[test]
fn registry_requirements_match_optional_and_hard_inspector_capabilities() {
    let requirements = |api| route_spec(api).unwrap().requirements;
    assert_eq!(
        requirements(api::ASSETS_EDITOR_ASSETS_CREATE_DATA_ASSET),
        &[
            RouteRequirement::OpenProject,
            RouteRequirement::DataManifest
        ]
    );
    assert_eq!(
        requirements(api::EDITOR_APPLICATION_EXIT_PLAY_MODE),
        &[RouteRequirement::RuntimeBackend]
    );
    assert_eq!(
        requirements(api::EDITOR_APPLICATION_RENDER_FRAME),
        &[
            RouteRequirement::RuntimeBackend,
            RouteRequirement::ActiveWorld,
        ]
    );
    for api in [
        api::INSPECTION_INSPECTOR_INSPECT,
        api::INSPECTION_INSPECTOR_GET_COMPONENT_SCHEMAS,
        api::INSPECTION_INSPECTOR_GET_ATTACHABLE_COMPONENTS,
        api::INSPECTION_INSPECTOR_DETACH_SCRIPT,
        api::INSPECTION_INSPECTOR_SET_SECTION_ENABLED,
        api::INSPECTION_INSPECTOR_REVERT_ALL,
    ] {
        assert_eq!(requirements(api), &[RouteRequirement::ActiveWorld]);
    }
    for api in [
        api::INSPECTION_INSPECTOR_GET_ATTACHABLE_SCRIPTS,
        api::INSPECTION_INSPECTOR_ATTACH_SCRIPT,
    ] {
        assert_eq!(
            requirements(api),
            &[
                RouteRequirement::ActiveWorld,
                RouteRequirement::CompiledScripts,
            ]
        );
    }
    for api in [
        api::INSPECTION_INSPECTOR_EDITOR_REGISTRY_REGISTER,
        api::INSPECTION_INSPECTOR_EDITOR_REGISTRY_GET_REGISTERED_EDITORS,
        api::UNDO_EDITOR_UNDO_CAN_UNDO,
        api::UNDO_EDITOR_UNDO_CAN_REDO,
        api::UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL,
        api::UNDO_EDITOR_UNDO_NEXT_REDO_LABEL,
        api::UNDO_EDITOR_UNDO_UNDO,
        api::UNDO_EDITOR_UNDO_REDO,
        api::SESSION_JOBS_ENQUEUE_IMPORT_ASSET,
        api::ASSETS_EDITOR_ASSETS_START_ASSET_EDITING,
        api::ASSETS_EDITOR_ASSETS_STOP_ASSET_EDITING,
        api::WORLD_SELECTION_NODES,
        api::WORLD_SELECTION_ACTIVE,
        api::WORLD_SELECTION_SET,
        api::WORLD_SELECTION_CLEAR,
        api::WORLD_WORLD_NODES_GET_ROOT_NODES,
        api::WORLD_WORLD_NODES_FIND_BY_NAME,
    ] {
        assert!(requirements(api).is_empty());
    }
}

#[test]
fn registry_routes_without_hard_world_requirements_dispatch_before_project_open() {
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_CAN_UNDO),
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_CAN_REDO),
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_NEXT_UNDO_LABEL),
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_NEXT_REDO_LABEL),
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_UNDO),
        EditorHostRequest::new(api::UNDO_EDITOR_UNDO_REDO),
        EditorHostRequest::new(api::SESSION_JOBS_ENQUEUE_IMPORT_ASSET)
            .with_argument("path", "assets/pending.png".into()),
        EditorHostRequest::new(api::ASSETS_EDITOR_ASSETS_START_ASSET_EDITING),
        EditorHostRequest::new(api::ASSETS_EDITOR_ASSETS_STOP_ASSET_EDITING),
        EditorHostRequest::new(api::WORLD_SELECTION_NODES),
        EditorHostRequest::new(api::WORLD_SELECTION_ACTIVE),
        EditorHostRequest::new(api::WORLD_SELECTION_SET),
        EditorHostRequest::new(api::WORLD_SELECTION_CLEAR),
        EditorHostRequest::new(api::WORLD_WORLD_NODES_GET_ROOT_NODES),
        EditorHostRequest::new(api::WORLD_WORLD_NODES_FIND_BY_NAME)
            .with_argument("name", "missing".into()),
    ] {
        let response = host.dispatch(request);
        assert!(response.is_success(), "{response:?}");
    }
}

#[test]
fn selection_set_rejects_values_outside_its_registry_contract() {
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::WORLD_SELECTION_SET).with_argument(
            "nodes",
            EditorHostValue::List(vec!["valid".into(), EditorHostValue::I64(4)]),
        ),
        EditorHostRequest::new(api::WORLD_SELECTION_SET)
            .with_argument("node", "one".into())
            .with_argument("nodes", EditorHostValue::List(vec!["two".into()])),
    ] {
        let response = host.dispatch(request);
        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }
}

#[test]
fn inspect_enforces_its_exclusive_non_empty_target_union() {
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::INSPECTION_INSPECTOR_INSPECT),
        EditorHostRequest::new(api::INSPECTION_INSPECTOR_INSPECT).with_argument("node", "".into()),
        EditorHostRequest::new(api::INSPECTION_INSPECTOR_INSPECT)
            .with_argument("nodes", EditorHostValue::List(Vec::new())),
        EditorHostRequest::new(api::INSPECTION_INSPECTOR_INSPECT)
            .with_argument("node", "one".into())
            .with_argument("nodes", EditorHostValue::List(vec!["two".into()])),
    ] {
        let response = host.dispatch(request);
        assert_eq!(
            response.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments
        );
    }
}

#[test]
fn generated_descriptors_are_in_exact_registry_parity() {
    let expected = route_specs()
        .copied()
        .map(acacia_editor_protocol::routes::RouteSpec::descriptor)
        .collect::<Vec<_>>();
    let mut host = EditorFixture::new();
    let response = host.dispatch(EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTES));
    let Some(EditorHostValue::List(actual)) = response.value else {
        panic!("DescribeRoutes must return a list");
    };
    assert_eq!(actual, expected);

    for (spec, descriptor) in route_specs().zip(actual.iter()) {
        let EditorHostValue::Object(fields) = descriptor else {
            panic!("descriptor must be an object");
        };
        assert_eq!(fields.len(), 9);
        assert_eq!(string_field(descriptor, "api"), spec.api);
        assert_eq!(string_field(descriptor, "kind"), spec.kind.as_str());
        assert_eq!(
            list_field(descriptor, "arguments").len(),
            spec.arguments.len()
        );
        assert_eq!(
            list_field(descriptor, "requirements").len(),
            spec.requirements.len()
        );
        assert_eq!(list_field(descriptor, "refresh").len(), spec.refresh.len());
        if spec.kind == RouteKind::Query {
            assert!(
                spec.refresh.is_empty(),
                "queries have no static refresh expectation"
            );
        }
    }
}

#[test]
fn plain_commands_never_advertise_a_success_value() {
    for spec in route_specs().filter(|spec| spec.kind == RouteKind::Command) {
        assert!(
            matches!(spec.result, "command result" | "no-op command result"),
            "{} advertises '{}' but is not CommandValue",
            spec.api,
            spec.result
        );
    }
}

#[test]
fn registry_argument_shape_is_executable_at_the_host_boundary() {
    let mut host = EditorFixture::new();
    let unknown = host.dispatch(
        EditorHostRequest::new(api::ASSETS_EDITOR_ASSETS_SEARCH)
            .with_argument("text", "hero".into()),
    );
    assert_eq!(
        unknown.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );

    let unsupported_import_settings = host.dispatch(
        EditorHostRequest::new(api::ASSETS_EDITOR_ASSETS_IMPORT)
            .with_argument("path", "assets/hero.png".into())
            .with_argument(
                "settings",
                EditorHostValue::Object(std::collections::BTreeMap::new()),
            ),
    );
    assert_eq!(
        unsupported_import_settings.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );

    let missing = host.dispatch(EditorHostRequest::new(api::WORLD_WORLD_NODES_CREATE_NODE));
    assert_eq!(
        missing.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );

    let mismatch_spec = route_spec(api::HEADLESS_SNAPSHOT).unwrap();
    let mismatch = host.dispatch_spec(
        mismatch_spec,
        &EditorHostRequest::new(api::HEADLESS_DESCRIBE_ROUTES),
    );
    assert_eq!(
        mismatch.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn inspect_surfaces_registered_custom_editors() {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    let mut host = EditorFixture::with_session(EditorSession::from_state(state));
    let descriptor = object([
        ("id", "mesh-editor".to_string().into()),
        (
            "componentType",
            "acacia.render3d.MeshRenderer3D".to_string().into(),
        ),
        ("displayName", "Mesh Renderer Editor".to_string().into()),
    ]);
    let registered = host.dispatch(
        EditorHostRequest::new(api::INSPECTION_INSPECTOR_EDITOR_REGISTRY_REGISTER)
            .with_argument("descriptor", descriptor),
    );
    assert!(registered.is_success(), "{registered:?}");

    let response = host.dispatch(
        EditorHostRequest::new(api::INSPECTION_INSPECTOR_INSPECT)
            .with_argument("node", node_id.into()),
    );
    let Some(EditorHostValue::Object(fields)) = response.value else {
        panic!("expected an inspect object");
    };
    let Some(EditorHostValue::List(editors)) = fields.get("customEditors") else {
        panic!("Inspect context should carry custom editors");
    };
    assert_eq!(editors.len(), 1);
}

#[test]
fn render_route_args_are_split_from_common_host_args() {
    let route_args_src = include_str!("../../host/route_args.rs");
    let render_route_args_src = include_str!("../../host/route_args/render.rs");
    assert!(route_args_src.contains("#[path = \"route_args/render.rs\"]\nmod render;"));
    for helper in [
        "pub(crate) fn host_vec3(",
        "pub(crate) fn host_vec4(",
        "pub(crate) fn optional_color_arg(",
        "pub(crate) fn parse_bake_directional_lights(",
        "pub(crate) fn parse_bake_point_lights(",
    ] {
        assert!(!route_args_src.contains(helper));
        assert!(render_route_args_src.contains(helper));
    }
    assert!(route_args_src.contains("pub(crate) fn vec3_arg("));
}

#[test]
fn command_host_values_are_split_from_snapshot_values() {
    let values_src = include_str!("../../host/values.rs");
    let command_values_src = include_str!("../../host/values/commands.rs");
    let snapshot_values_src = include_str!("../../host/values/snapshot.rs");
    for helper in ["pub fn command_response(", "fn command_error_kind("] {
        assert!(!values_src.contains(helper));
        assert!(command_values_src.contains(helper));
    }
    for helper in [
        "snapshot_value",
        "world_node_value_with_children",
        "asset_value",
        "console_entry_value",
    ] {
        assert!(!values_src.contains(&format!("pub(crate) fn {helper}(")));
        assert!(snapshot_values_src.contains(&format!("pub(crate) fn {helper}")));
    }
}

#[cfg(feature = "editor-package-acacia-graph")]
#[test]
fn shader_graph_compile_route_accepts_graph_color_vector_args() {
    fn numbers(values: [f64; 4]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }
    let mut host = EditorFixture::new();
    let response = host.dispatch(
        EditorHostRequest::new(api::AUTHORING_SHADER_GRAPH_COMPILE)
            .with_argument(
                "nodes",
                EditorHostValue::List(vec![object([
                    ("id", EditorHostValue::F64(1.0)),
                    ("kind", "color".into()),
                    ("value", numbers([0.2, 0.4, 0.6, 1.0])),
                ])]),
            )
            .with_argument("output", EditorHostValue::F64(1.0)),
    );
    assert!(response.is_success(), "{response:?}");
}

#[cfg(feature = "editor-package-acacia-rendering3d")]
#[test]
fn lighting_bake_route_accepts_render3d_vector_and_light_args() {
    fn vec3(values: [f64; 3]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }
    let mut host = EditorFixture::new();
    let response = host.dispatch(
        EditorHostRequest::new(api::AUTHORING_LIGHTING_BAKE_PROBES)
            .with_argument("probes", EditorHostValue::List(vec![vec3([0.0, 1.0, 0.0])]))
            .with_argument("ambient", vec3([0.1, 0.2, 0.3]))
            .with_argument(
                "directionalLights",
                EditorHostValue::List(vec![object([
                    ("color", vec3([1.0, 0.9, 0.8])),
                    ("intensity", EditorHostValue::F64(0.5)),
                ])]),
            )
            .with_argument(
                "pointLights",
                EditorHostValue::List(vec![object([
                    ("position", vec3([0.0, 2.0, 0.0])),
                    ("color", vec3([0.3, 0.4, 0.5])),
                    ("intensity", EditorHostValue::F64(1.0)),
                    ("range", EditorHostValue::F64(4.0)),
                ])]),
            ),
    );
    assert!(response.is_success(), "{response:?}");
    let Some(EditorHostValue::List(samples)) = response.value else {
        panic!("expected baked probe samples");
    };
    assert_eq!(samples.len(), 1);
}
