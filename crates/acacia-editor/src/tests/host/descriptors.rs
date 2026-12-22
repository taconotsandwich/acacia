use std::collections::BTreeSet;

use acacia_editor_protocol::routes::{RouteKind, RouteRequirement, api, route_spec, route_specs};

use super::*;

#[test]
fn host_describes_one_registry_spec_for_agent_discovery() {
    crate::initialize_editor_registry();
    let value = route_spec(api::PROJECT_IMPORT).unwrap().descriptor();
    assert_eq!(string_field(&value, "api"), api::PROJECT_IMPORT);
    assert_eq!(string_field(&value, "kind"), "job");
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
            "scope",
        ])
    );
    let args = list_field(&value, "arguments");
    let paths = args
        .iter()
        .find(|argument| string_field(argument, "name") == "paths")
        .expect("paths must be described");
    assert!(!bool_field(paths, "required"));
    assert_eq!(string_field(paths, "type"), "list<string>");
    assert!(
        args.iter()
            .any(|argument| { string_field(argument, "name") == "force" && !bool_field(argument, "required") })
    );
    assert!(!fields.contains_key("routeId"));
    assert!(!fields.contains_key("schemaVersion"));
    assert!(!fields.contains_key("request"));
}

#[test]
fn input_descriptors_match_the_executable_single_or_list_contract() {
    crate::initialize_editor_registry();
    for (api, argument_name) in [
        (api::EDITOR_SESSION_APPLICATION_SEND_INPUT, "keys"),
        (api::EDITOR_SESSION_APPLICATION_SEND_POINTER, "buttons"),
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
    crate::initialize_editor_registry();
    let requirements = |api| route_spec(api).unwrap().requirements;
    assert_eq!(
        requirements(api::EDITOR_SESSION_ASSETS_CREATE_DATA_ASSET),
        &[RouteRequirement::OpenProject, RouteRequirement::DataManifest]
    );
    assert_eq!(
        requirements(api::EDITOR_SESSION_APPLICATION_EXIT_PLAY_MODE),
        &[RouteRequirement::RuntimeBackend]
    );
    assert_eq!(
        requirements(api::EDITOR_SESSION_APPLICATION_RENDER_FRAME),
        &[RouteRequirement::RuntimeBackend, RouteRequirement::ActiveWorld,]
    );
    for api in [
        api::EDITOR_SESSION_INSPECTOR_INSPECT,
        api::EDITOR_SESSION_INSPECTOR_GET_COMPONENT_SCHEMAS,
        api::EDITOR_SESSION_INSPECTOR_GET_ATTACHABLE_COMPONENTS,
        api::EDITOR_SESSION_INSPECTOR_DETACH_SCRIPT,
        api::EDITOR_SESSION_INSPECTOR_SET_SECTION_ENABLED,
        api::EDITOR_SESSION_INSPECTOR_REVERT_ALL,
    ] {
        assert_eq!(requirements(api), &[RouteRequirement::ActiveWorld]);
    }
    for api in [
        api::EDITOR_SESSION_INSPECTOR_GET_ATTACHABLE_SCRIPTS,
        api::EDITOR_SESSION_INSPECTOR_ATTACH_SCRIPT,
    ] {
        assert_eq!(
            requirements(api),
            &[RouteRequirement::ActiveWorld, RouteRequirement::CompiledScripts,]
        );
    }
    for api in [
        api::EDITOR_SESSION_UNDO_CAN_UNDO,
        api::EDITOR_SESSION_UNDO_CAN_REDO,
        api::EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL,
        api::EDITOR_SESSION_UNDO_NEXT_REDO_LABEL,
        api::EDITOR_SESSION_UNDO_UNDO,
        api::EDITOR_SESSION_UNDO_REDO,
        api::EDITOR_SESSION_JOBS_LIST,
        api::EDITOR_SESSION_ASSETS_START_ASSET_EDITING,
        api::EDITOR_SESSION_ASSETS_STOP_ASSET_EDITING,
        api::EDITOR_SESSION_SELECTION_NODES,
        api::EDITOR_SESSION_SELECTION_ACTIVE,
        api::EDITOR_SESSION_SELECTION_SET,
        api::EDITOR_SESSION_SELECTION_CLEAR,
        api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES,
        api::EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME,
    ] {
        assert!(requirements(api).is_empty());
    }
}

#[test]
fn registry_routes_without_hard_world_requirements_dispatch_before_project_open() {
    crate::initialize_editor_registry();
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_CAN_UNDO),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_CAN_REDO),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_NEXT_UNDO_LABEL),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_NEXT_REDO_LABEL),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_UNDO),
        EditorHostRequest::new(api::EDITOR_SESSION_UNDO_REDO),
        EditorHostRequest::new(api::EDITOR_SESSION_JOBS_LIST),
        EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_START_ASSET_EDITING),
        EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_STOP_ASSET_EDITING),
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_NODES),
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_ACTIVE),
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_SET),
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_CLEAR),
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_GET_ROOT_NODES),
        EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_FIND_BY_NAME).with_argument("name", "missing".into()),
    ] {
        let response = host.dispatch(request);
        assert!(response.is_success(), "{response:?}");
    }
}

#[test]
fn selection_set_rejects_values_outside_its_registry_contract() {
    crate::initialize_editor_registry();
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_SET).with_argument(
            "nodes",
            EditorHostValue::List(vec!["valid".into(), EditorHostValue::I64(4)]),
        ),
        EditorHostRequest::new(api::EDITOR_SESSION_SELECTION_SET)
            .with_argument("node", "one".into())
            .with_argument("nodes", EditorHostValue::List(vec!["two".into()])),
    ] {
        let response = host.dispatch(request);
        assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    }
}

#[test]
fn inspect_enforces_its_exclusive_non_empty_target_union() {
    crate::initialize_editor_registry();
    let mut host = EditorFixture::new();
    for request in [
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_INSPECT),
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_INSPECT).with_argument("node", "".into()),
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_INSPECT)
            .with_argument("nodes", EditorHostValue::List(Vec::new())),
        EditorHostRequest::new(api::EDITOR_SESSION_INSPECTOR_INSPECT)
            .with_argument("node", "one".into())
            .with_argument("nodes", EditorHostValue::List(vec!["two".into()])),
    ] {
        let response = host.dispatch(request);
        assert_eq!(response.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
    }
}

#[test]
fn generated_descriptors_are_in_exact_registry_parity() {
    crate::initialize_editor_registry();
    for spec in route_specs() {
        let descriptor = (*spec).descriptor();
        let EditorHostValue::Object(fields) = &descriptor else {
            panic!("descriptor must be an object");
        };
        assert_eq!(fields.len(), 9);
        assert_eq!(string_field(&descriptor, "api"), spec.api);
        assert_eq!(string_field(&descriptor, "kind"), spec.kind.as_str());
        assert_eq!(string_field(&descriptor, "scope"), spec.scope.as_str());
        assert_eq!(list_field(&descriptor, "arguments").len(), spec.arguments.len());
        assert_eq!(list_field(&descriptor, "requirements").len(), spec.requirements.len());
        assert_eq!(list_field(&descriptor, "refresh").len(), spec.refresh.len());
        if spec.kind == RouteKind::Query {
            assert!(spec.refresh.is_empty(), "queries have no static refresh expectation");
        }
    }
}

#[test]
fn plain_commands_never_advertise_a_success_value() {
    crate::initialize_editor_registry();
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
    crate::initialize_editor_registry();
    let mut host = EditorFixture::new();
    let unknown =
        host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_ASSETS_SEARCH).with_argument("text", "hero".into()));
    assert_eq!(unknown.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);

    let unsupported_import_settings = host.dispatch(
        EditorHostRequest::new(api::PROJECT_IMPORT)
            .with_argument("paths", EditorHostValue::List(vec!["assets/hero.png".into()]))
            .with_argument("settings", EditorHostValue::Object(std::collections::BTreeMap::new())),
    );
    assert_eq!(
        unsupported_import_settings.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );

    for (argument, value) in [
        ("target", EditorHostValue::from("linux")),
        ("role", EditorHostValue::from("server")),
        ("source", EditorHostValue::from("model.glb")),
        ("publishBaseline", EditorHostValue::Bool(true)),
        ("importCacheRetry", EditorHostValue::from("off")),
    ] {
        let command_line_only = host.dispatch(
            EditorHostRequest::new(api::PROJECT_IMPORT)
                .with_argument("paths", EditorHostValue::List(vec!["assets/hero.png".into()]))
                .with_argument(argument, value),
        );
        assert_eq!(
            command_line_only.error.unwrap().kind,
            EditorHostErrorKind::InvalidArguments,
            "{argument}"
        );
    }

    let missing = host.dispatch(EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE));
    assert_eq!(missing.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);

    let mismatch_spec = route_spec(api::EDITOR_SESSION_SNAPSHOT).unwrap();
    let mismatch = host.dispatch_spec(
        mismatch_spec,
        &EditorHostRequest::new(api::EDITOR_SESSION_WORLD_NODES_CREATE_NODE),
    );
    assert_eq!(mismatch.error.unwrap().kind, EditorHostErrorKind::InvalidArguments);
}

#[test]
fn a_bare_session_has_no_route_for_builds_and_script_reloads() {
    crate::initialize_editor_registry();
    let mut host = EditorFixture::new();
    for api in [
        api::PROJECT_BUILD,
        api::PROJECT_SCRIPTS_BUILD,
        api::EDITOR_SESSION_SCRIPTING_RELOAD_SCRIPTS,
    ] {
        let error = host
            .dispatch(EditorHostRequest::new(api))
            .error
            .unwrap_or_else(|| panic!("a bare session answered {api}"));
        assert_eq!(error.kind, EditorHostErrorKind::MissingRoute, "{api}");
    }
}
