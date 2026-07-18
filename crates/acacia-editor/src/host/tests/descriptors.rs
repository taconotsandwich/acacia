use super::*;

#[test]
fn host_describes_one_route_for_agent_discovery() {
    let mut host = EditorHost::new();

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
            .with_argument("route", "Acacia.Editor.Assets.EditorAssets.Import".into()),
    );

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(
        string_field(&value, "api"),
        "Acacia.Editor.Assets.EditorAssets.Import"
    );
    assert_eq!(
        string_field(&value, "routeId"),
        "Acacia.Editor.Assets.EditorAssets.Import"
    );
    assert_eq!(u64_field(&value, "protocolVersion"), EDITOR_PROTOCOL_V1);
    assert_eq!(u64_field(&value, "schemaVersion"), EDITOR_ROUTE_SCHEMA_V1);
    assert_eq!(string_field(&value, "kind"), "command+value");
    let request = object_field_value(&value, "request");
    assert!(bool_field(request, "expectsResult"));
    let args = list_field(request, "arguments");
    let path = args
        .iter()
        .find(|arg| string_field(arg, "name") == "path")
        .expect("path arg should be described");
    assert!(bool_field(path, "required"));
    assert_eq!(string_field(path, "type"), "string");
    assert!(args
        .iter()
        .any(|arg| string_field(arg, "name") == "force" && !bool_field(arg, "required")));
}

#[test]
fn inspect_surfaces_registered_custom_editors() {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    // Register a custom inspector editor (OnInspectorGUI) for a component.
    let descriptor = object([
        ("id", "mesh-editor".to_string().into()),
        (
            "componentType",
            "acacia.render3d.MeshRenderer3D".to_string().into(),
        ),
        ("displayName", "Mesh Renderer Editor".to_string().into()),
    ]);
    host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.InspectorEditorRegistry.Register")
            .with_argument("descriptor", descriptor),
    );

    // Inspecting a node now carries the registered editor so the UI can
    // render it instead of the generated fields.
    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
            .with_argument("node", node_id.into()),
    );
    let Some(EditorHostValue::Object(fields)) = response.value else {
        panic!("expected an inspect object");
    };
    let Some(EditorHostValue::List(editors)) = fields.get("customEditors") else {
        panic!("Inspect context should carry a customEditors list");
    };
    assert_eq!(
        editors.len(),
        1,
        "the registered custom editor must surface in Inspect"
    );
}

#[test]
fn descriptor_supported_routes_are_split_from_descriptor_contracts() {
    let descriptor_src = include_str!("../routes/descriptors.rs");
    let catalog_src = include_str!("../routes/descriptors/catalog.rs");
    let contract_src = include_str!("../routes/descriptors/contract.rs");

    assert!(
        descriptor_src.contains("#[path = \"descriptors/catalog.rs\"]\nmod catalog;"),
        "descriptor module must keep supported route catalog in a focused submodule"
    );
    assert!(
        descriptor_src.contains("pub(in crate::host) use catalog::SUPPORTED_ROUTES;"),
        "descriptor module must re-export the supported route catalog through the existing API"
    );
    assert!(
        catalog_src.contains("pub(in crate::host) const SUPPORTED_ROUTES"),
        "descriptor catalog module must own SUPPORTED_ROUTES"
    );
    assert!(
        !descriptor_src.contains("const SUPPORTED_ROUTES"),
        "descriptor contract/lookup module must not own the route catalog"
    );
    assert!(
        descriptor_src.contains("#[path = \"descriptors/contract.rs\"]\nmod contract;"),
        "descriptor module must keep route contract validation in a focused submodule"
    );
    assert!(
        descriptor_src
            .contains("pub(in crate::host) use contract::validate_route_descriptor_contract;"),
        "descriptor module must re-export route contract validation through the existing API"
    );
    for helper in [
        "validate_route_descriptor_contract",
        "host_object_fields",
        "host_string_field",
        "host_u64_field",
    ] {
        assert!(
            !descriptor_src.contains(&format!("fn {helper}")),
            "descriptor provider registry must not own contract helper `{helper}`"
        );
        assert!(
            contract_src.contains(&format!("fn {helper}")),
            "descriptor contract module must own contract helper `{helper}`"
        );
    }
}

#[test]
fn render_route_args_are_split_from_common_host_args() {
    let route_args_src = include_str!("../route_args.rs");
    let render_route_args_src = include_str!("../route_args/render.rs");

    assert!(
        route_args_src.contains("#[path = \"route_args/render.rs\"]\nmod render;"),
        "common route_args must load render-specific helpers through a focused submodule"
    );
    for helper in [
        "pub(crate) fn host_vec3(",
        "pub(crate) fn host_vec4(",
        "pub(crate) fn optional_color_arg(",
        "pub(crate) fn parse_bake_directional_lights(",
        "pub(crate) fn parse_bake_point_lights(",
    ] {
        assert!(
            !route_args_src.contains(helper),
            "common route_args module must not own render helper `{helper}`"
        );
        assert!(
            render_route_args_src.contains(helper),
            "render route_args module must own render helper `{helper}`"
        );
    }
    assert!(
        route_args_src.contains("pub(crate) fn vec3_arg("),
        "generic world transform vector parsing stays in common route_args"
    );
}

#[test]
fn command_host_values_are_split_from_snapshot_values() {
    let values_src = include_str!("../values.rs");
    let command_values_src = include_str!("../values/commands.rs");
    let snapshot_values_src = include_str!("../values/snapshot.rs");

    assert!(
        values_src.contains("#[path = \"values/commands.rs\"]\nmod commands;"),
        "host values must load command result conversion through a focused submodule"
    );
    for helper in [
        "pub(crate) fn command_response(",
        "fn command_error_kind(",
        "pub(crate) fn project_error_response(",
    ] {
        assert!(
            !values_src.contains(helper),
            "general host values module must not own command helper `{helper}`"
        );
        assert!(
            command_values_src.contains(helper),
            "command values module must own command helper `{helper}`"
        );
    }
    assert!(
        values_src.contains("#[path = \"values/snapshot.rs\"]\nmod snapshot;"),
        "host values must load snapshot serialization through a focused submodule"
    );
    for helper in [
        "snapshot_value",
        "world_node_value_with_children",
        "asset_value",
        "console_entry_value",
    ] {
        assert!(
            !values_src.contains(&format!("pub(crate) fn {helper}(")),
            "general host values module must not own exported snapshot helper `{helper}`"
        );
        assert!(
            snapshot_values_src.contains(&format!("pub(crate) fn {helper}")),
            "snapshot values module must own exported snapshot helper `{helper}`"
        );
    }
    for helper in [
        "world_node_value",
        "inspector_field_value",
        "diagnostic_value",
    ] {
        assert!(
            !values_src.contains(&format!("fn {helper}(")),
            "general host values module must not own private snapshot helper `{helper}`"
        );
        assert!(
            snapshot_values_src.contains(&format!("fn {helper}(")),
            "snapshot values module must own private snapshot helper `{helper}`"
        );
    }
    assert!(
        values_src.contains("pub(crate) use snapshot::{"),
        "host values must re-export snapshot helpers through the existing API"
    );
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn shader_graph_compile_route_accepts_render_color_vector_args() {
    fn numbers(values: [f64; 4]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }

    let mut host = EditorHost::new();
    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Authoring.ShaderGraph.Compile")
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

#[cfg(feature = "editor-package-acacia-render3d")]
#[test]
fn lighting_bake_route_accepts_render3d_vector_and_light_args() {
    fn vec3(values: [f64; 3]) -> EditorHostValue {
        EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
    }

    let mut host = EditorHost::new();
    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Authoring.Lighting.BakeProbes")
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
        panic!("expected baked probe sample list");
    };
    assert_eq!(samples.len(), 1);
}

#[test]
fn asset_route_descriptors_are_split_by_asset_domain() {
    let assets_src = include_str!("../routes/descriptors/assets.rs");
    let browser_src = include_str!("../routes/descriptors/assets/browser.rs");
    let creation_src = include_str!("../routes/descriptors/assets/creation.rs");
    let editing_src = include_str!("../routes/descriptors/assets/editing.rs");
    let ui_src = include_str!("../routes/descriptors/assets/ui.rs");

    for module in ["browser", "creation", "editing"] {
        assert!(
            assets_src.contains(&format!("#[path = \"assets/{module}.rs\"]\nmod {module};")),
            "asset descriptor dispatcher must keep `{module}` routes in a focused submodule"
        );
    }
    assert!(
        assets_src.contains(
            "#[cfg(feature = \"editor-package-acacia-ui\")]\n#[path = \"assets/ui.rs\"]\nmod ui;"
        ),
        "asset descriptor dispatcher must package-gate UI asset descriptors at the module boundary"
    );
    assert!(
        !assets_src.contains("route_descriptor("),
        "asset descriptor dispatcher must not own concrete route descriptor payloads"
    );
    for route in [
        "AssetImporterRegistry.GetImporters",
        "EditorAssets.GetAssets",
        "EditorAssets.Reimport",
    ] {
        assert!(
            browser_src.contains(route),
            "asset browser descriptor module must own `{route}`"
        );
        assert!(
            !assets_src.contains(route),
            "asset descriptor dispatcher must not own browser route `{route}`"
        );
    }
    for route in [
        "EditorAssets.Import",
        "EditorAssets.CreatePrimitiveMesh",
        "EditorAssets.CreateDataAsset",
    ] {
        assert!(
            creation_src.contains(route),
            "asset creation descriptor module must own `{route}`"
        );
        assert!(
            !assets_src.contains(route),
            "asset descriptor dispatcher must not own creation route `{route}`"
        );
    }
    for route in [
        "EditorAssets.Rename",
        "EditorAssets.SetField",
        "NodeAssets.SetNodeField",
    ] {
        assert!(
            editing_src.contains(route),
            "asset editing descriptor module must own `{route}`"
        );
        assert!(
            !assets_src.contains(route),
            "asset descriptor dispatcher must not own editing route `{route}`"
        );
    }
    for route in [
        "EditorAssets.CreateUIDocument",
        "UIDocuments.SetStyleProperty",
        "UIDocuments.PrepareAuthoringIds",
    ] {
        assert!(
            ui_src.contains(route),
            "UI asset descriptor module must own `{route}`"
        );
        assert!(
            !assets_src.contains(route),
            "asset descriptor dispatcher must not own UI route `{route}`"
        );
    }
}

#[test]
fn host_describes_every_supported_route() {
    let mut host = EditorHost::new();

    let response = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Headless.DescribeRoutes",
    ));

    assert!(response.is_success());
    let EditorHostValue::List(descriptors) = response.value.unwrap() else {
        panic!("expected descriptor list");
    };
    assert_eq!(descriptors.len(), EditorHost::supported_routes().len());
    assert!(descriptors.iter().any(|descriptor| {
        string_field(descriptor, "api") == "Acacia.Editor.Headless.DescribeRoute"
    }));
    assert!(descriptors.iter().all(|descriptor| {
        !list_field(object_field_value(descriptor, "request"), "arguments")
            .iter()
            .any(|arg| string_field(arg, "name").is_empty())
    }));
    assert!(descriptors.iter().all(|descriptor| {
        !list_field(object_field_value(descriptor, "request"), "arguments")
            .iter()
            .any(|arg| object_has_field(arg, "aliases"))
    }));
    assert!(descriptors.iter().all(|descriptor| {
        string_field(descriptor, "routeId") == string_field(descriptor, "api")
            && u64_field(descriptor, "protocolVersion") == EDITOR_PROTOCOL_V1
            && u64_field(descriptor, "schemaVersion") == EDITOR_ROUTE_SCHEMA_V1
    }));
    routes::descriptors::validate_route_descriptor_contract(&descriptors)
        .unwrap_or_else(|errors| panic!("route descriptors violate contract: {errors:?}"));
}

#[test]
fn route_descriptor_contract_rejects_missing_required_fields() {
    let mut descriptor = routes::descriptors::route_descriptor(
        "Acacia.Editor.Test.Missing",
        "query",
        "Test route.",
        Vec::new(),
        "unit",
        Vec::new(),
    );
    let EditorHostValue::Object(fields) = &mut descriptor else {
        panic!("descriptor should be an object");
    };
    fields.remove("routeId");
    fields.remove("protocolVersion");

    let errors =
        routes::descriptors::validate_route_descriptor_contract(&[descriptor]).unwrap_err();
    assert!(errors.iter().any(|error| error.contains("missing routeId")));
    assert!(errors
        .iter()
        .any(|error| error.contains("missing protocolVersion")));
}

#[test]
fn route_descriptor_contract_rejects_stale_versions_and_route_ids() {
    let mut descriptor = routes::descriptors::route_descriptor(
        "Acacia.Editor.Test.Stale",
        "query",
        "Test route.",
        Vec::new(),
        "unit",
        Vec::new(),
    );
    let EditorHostValue::Object(fields) = &mut descriptor else {
        panic!("descriptor should be an object");
    };
    fields.insert("routeId".to_string(), "Acacia.Editor.Test.Old".into());
    fields.insert("protocolVersion".to_string(), u64::MAX.into());
    fields.insert("schemaVersion".to_string(), 999_u64.into());

    let errors =
        routes::descriptors::validate_route_descriptor_contract(&[descriptor]).unwrap_err();
    assert!(errors.iter().any(|error| error.contains("does not match")));
    assert!(errors.iter().any(|error| error.contains("protocolVersion")));
    assert!(errors.iter().any(|error| error.contains("schemaVersion")));
}

#[test]
fn route_descriptor_contract_rejects_duplicate_route_ids() {
    let first = routes::descriptors::route_descriptor(
        "Acacia.Editor.Test.Dupe",
        "query",
        "Test route.",
        Vec::new(),
        "unit",
        Vec::new(),
    );
    let second = routes::descriptors::route_descriptor(
        "Acacia.Editor.Test.Dupe",
        "query",
        "Test route.",
        Vec::new(),
        "unit",
        Vec::new(),
    );

    let errors =
        routes::descriptors::validate_route_descriptor_contract(&[first, second]).unwrap_err();
    assert!(errors
        .iter()
        .any(|error| error.contains("duplicate routeId")));
}

#[test]
fn route_descriptor_contract_accepts_additive_fields() {
    let mut descriptor = routes::descriptors::route_descriptor(
        "Acacia.Editor.Test.Additive",
        "query",
        "Test route.",
        Vec::new(),
        "unit",
        Vec::new(),
    );
    let EditorHostValue::Object(fields) = &mut descriptor else {
        panic!("descriptor should be an object");
    };
    fields.insert("futureField".to_string(), "safe to ignore".into());

    routes::descriptors::validate_route_descriptor_contract(&[descriptor]).unwrap();
}

#[test]
fn host_route_contract_reports_missing_route_descriptions() {
    let mut host = EditorHost::new();

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
            .with_argument("route", "Acacia.Editor.Does.Not.Exist".into()),
    );

    assert!(!response.is_success());
    let error = response.error.expect("missing route returns an error");
    assert_eq!(error.kind, EditorHostErrorKind::MissingRoute);
    assert!(error.message.contains("Acacia.Editor.Does.Not.Exist"));
}

#[test]
fn host_route_descriptions_do_not_advertise_old_alias_arguments() {
    let mut host = EditorHost::new();

    let search = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
            .with_argument("route", "Acacia.Editor.Assets.EditorAssets.Search".into()),
    );
    let search_args = list_field(
        object_field_value(search.value.as_ref().unwrap(), "request"),
        "arguments",
    );
    assert_eq!(search_args.len(), 1);
    assert_eq!(string_field(&search_args[0], "name"), "query");

    let create = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute")
            .with_argument("route", "Acacia.Editor.World.WorldNodes.CreateNode".into()),
    );
    let create_args = list_field(
        object_field_value(create.value.as_ref().unwrap(), "request"),
        "arguments",
    );
    assert_eq!(create_args.len(), 1);
    assert_eq!(string_field(&create_args[0], "name"), "options");

    let transform = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Headless.DescribeRoute").with_argument(
            "route",
            "Acacia.Editor.World.WorldNodes.SetTransform2D".into(),
        ),
    );
    let transform_args = list_field(
        object_field_value(transform.value.as_ref().unwrap(), "request"),
        "arguments",
    );
    let names = transform_args
        .iter()
        .map(|arg| string_field(arg, "name"))
        .collect::<Vec<_>>();
    assert_eq!(names, vec!["node", "transform"]);
    assert!(bool_field(&transform_args[1], "required"));
}

#[test]
fn host_routes_reject_or_ignore_old_top_level_alias_shapes() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_dir = project_dir.join("assets/custom");
    std::fs::create_dir_all(&asset_dir).unwrap();
    std::fs::write(asset_dir.join("hero.txt"), "hero").unwrap();
    std::fs::write(asset_dir.join("villain.txt"), "villain").unwrap();
    service.register_asset("assets/custom/hero.txt");
    service.register_asset("assets/custom/villain.txt");
    let root_id = service.snapshot().nodes[0].id.clone();
    let mut host = EditorHost::with_service(service);

    let structured_search = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Search")
            .with_argument("query", object([("text", "hero".to_string().into())])),
    );
    let structured_assets = list_field(structured_search.value.as_ref().unwrap(), "assets");
    assert!(structured_assets
        .iter()
        .all(|asset| string_field(asset, "path").contains("hero")));

    let top_level_search = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Search")
            .with_argument("text", "hero".into()),
    );
    let top_level_assets = list_field(top_level_search.value.as_ref().unwrap(), "assets");
    assert!(top_level_assets
        .iter()
        .any(|asset| string_field(asset, "path") == "assets/custom/villain.txt"));

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode")
            .with_argument("name", "TopLevelAliasShouldNotApply".into())
            .with_argument("parent", root_id.clone().into()),
    );
    assert_eq!(
        created.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );

    let top_level_transform = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform")
            .with_argument("node", root_id.into())
            .with_argument("position", f64_list([1.0, 2.0, 3.0]))
            .with_argument("rotation", f64_list([0.0, 0.0, 0.0, 1.0]))
            .with_argument("scale", f64_list([1.0, 1.0, 1.0])),
    );
    assert_eq!(
        top_level_transform.error.unwrap().kind,
        EditorHostErrorKind::MissingRoute
    );
}
