use super::*;
use crate::service::EditorCommandStatus;
use crate::state::Node;
use crate::state::{EditorState, SerializedReferenceEditorMetadata};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDescriptor, ComponentDimension,
    DescriptorKey, DescriptorManifest, DescriptorValue, FieldDescriptor, FieldType,
    ReferenceContract, ReferenceImplementer,
};
use acacia_node::NodeFile;
use acacia_scripting_core::field_map::{
    dynamic_toml_to_binary, seal_field_map_metadata_layout_fingerprints, AggregateLeaf,
    DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FieldBlobEntry,
    FieldEntry, FieldMapMetadata, FieldMapResource, ReferenceBinding,
    ReferenceContract as FieldMapReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer as FieldMapReferenceImplementer, ReferenceTypeEntry,
    SerializedTypeOwnerKind, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_U8, FIELD_TAG_REFERENCE_RID,
};
use std::path::Path;

#[derive(Debug)]
struct LogPlayBackend {
    step_logs: Vec<PlayLog>,
    active: bool,
}

impl LogPlayBackend {
    fn new(step_logs: Vec<PlayLog>) -> Self {
        Self {
            step_logs,
            active: false,
        }
    }
}

impl PlayModeBackend for LogPlayBackend {
    fn set_viewport_size(
        &mut self,
        _width: u32,
        _height: u32,
    ) -> Result<(), crate::play::PlayError> {
        Ok(())
    }

    fn enter(
        &mut self,
        _world: &NodeFile,
        _project_root: &Path,
    ) -> Result<PlayStepResult, crate::play::PlayError> {
        self.active = true;
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, _frames: u32) -> Result<PlayStepResult, crate::play::PlayError> {
        Ok(PlayStepResult {
            frame: 1,
            logs: self.step_logs.clone(),
        })
    }

    fn exit(&mut self) -> Result<(), crate::play::PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, crate::play::PlayError> {
        Err(crate::play::PlayError::NotActive)
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

#[test]
fn inspector_schema_values_are_split_from_route_dispatch() {
    let route_src = include_str!("routes/inspection.rs");
    let args_src = include_str!("routes/inspection/args.rs");
    let components_src = include_str!("routes/inspection/components.rs");
    let registry_src = include_str!("routes/inspection/registry.rs");
    let schema_src = include_str!("routes/inspection/schema.rs");
    let schema_value_src = include_str!("routes/inspection/schema/value.rs");
    let scripts_src = include_str!("routes/inspection/scripts.rs");
    let values_src = include_str!("routes/inspection/values.rs");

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
        "inspector_get_value_route",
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
    for helper in [
        "script_name_arg",
        "node_scripts_value",
        "inspector_attachable_scripts_route",
        "inspector_attach_script_route",
        "inspector_detach_script_route",
        "inspector_set_script_enabled_route",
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
    let world_src = include_str!("routes/world.rs");
    let inspector_src = include_str!("routes/world/inspector.rs");
    let node_assets_src = include_str!("routes/world/node_assets.rs");
    let selection_src = include_str!("routes/world/selection.rs");
    let transforms_src = include_str!("routes/world/transforms.rs");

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
    let application_src = include_str!("routes/application.rs");
    let play_src = include_str!("routes/application/play.rs");

    assert!(
        application_src.contains("#[path = \"application/play.rs\"]\nmod play_routes;"),
        "application routes must keep play/backend behavior in a focused submodule"
    );
    for helper in [
        "enter_play_with_backend",
        "step_play_with_backend",
        "play_state_snapshot",
        "send_command_to_backend",
        "send_input_to_backend",
        "send_pointer_to_backend",
        "render_frame_route",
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
    let build_src = include_str!("routes/build.rs");
    let scripts_src = include_str!("routes/build/scripts.rs");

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
    let mut host = EditorHost::new();

    for request in [
        EditorHostRequest::value("Acacia.Editor.EditorApplication.PlayStateSnapshot"),
        EditorHostRequest::command("Acacia.Editor.EditorApplication.SendCommand")
            .with_argument("script", "Game".into())
            .with_argument("value", "go".into()),
        EditorHostRequest::command("Acacia.Editor.EditorApplication.SendInput").with_argument(
            "keys",
            EditorHostValue::List(vec![EditorHostValue::String("ArrowRight".to_string())]),
        ),
        EditorHostRequest::command("Acacia.Editor.EditorApplication.SendPointer")
            .with_argument("x", EditorHostValue::F64(16.0))
            .with_argument("y", EditorHostValue::F64(24.0)),
        EditorHostRequest::command("Acacia.Editor.EditorApplication.RenderFrame")
            .with_argument("path", "frame.png".into()),
    ] {
        let response = host.dispatch(request);
        let error = response.error.expect("missing backend must be an error");
        assert_eq!(error.kind, EditorHostErrorKind::State);
        assert!(error.message.contains("No play backend is installed"));
    }
}

#[test]
fn host_selection_routes_round_trip_multi_selection() {
    let mut state = EditorState::default();
    state.set_nodes(vec![
        Node::new("node-a", "Node A"),
        Node::new("node-b", "Node B"),
    ]);
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    let set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.Selection.Set").with_argument(
            "nodes",
            EditorHostValue::List(vec![
                EditorHostValue::String("node-a".to_string()),
                EditorHostValue::String("node-b".to_string()),
            ]),
        ),
    );
    assert!(set.is_success(), "selection set failed: {set:?}");

    let active = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.Selection.Active",
    ));
    assert_eq!(active.value.as_ref().unwrap().as_str(), Some("node-a"));

    let selected = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.Selection.Nodes",
    ));
    assert_eq!(
        selected.value.unwrap(),
        EditorHostValue::List(vec![
            EditorHostValue::String("node-a".to_string()),
            EditorHostValue::String("node-b".to_string()),
        ])
    );

    let clear = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.World.Selection.Clear",
    ));
    assert!(clear.is_success(), "selection clear failed: {clear:?}");
    let active = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.Selection.Active",
    ));
    assert_eq!(active.value, Some(EditorHostValue::Null));
}

fn test_node_file(nodes: Vec<acacia_node::NodeData>) -> acacia_node::NodeFile {
    acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::from_u128(0xfeed),
            name: "TestWorld".to_string(),
            format_version: 1,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes,
    }
}

fn test_node_2d(id: uuid::Uuid, name: &str, position: [f32; 2]) -> acacia_node::NodeData {
    acacia_node::NodeData {
        id,
        name: name.to_string(),
        order: 0,
        parent: None,
        dimension: Some("2d".to_string()),
        transform_3d: None,
        transform_2d: Some(acacia_node::Transform2DData {
            position,
            rotation: 0.0,
            scale: [1.0, 1.0],
        }),
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn test_node_3d(id: uuid::Uuid, name: &str, position: [f32; 3]) -> acacia_node::NodeData {
    acacia_node::NodeData {
        id,
        name: name.to_string(),
        order: 0,
        parent: None,
        dimension: Some("3d".to_string()),
        transform_3d: Some(acacia_node::Transform3DData {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components: toml::Table::new(),
        scripts: toml::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

#[test]
fn overlay_live_transforms_matches_by_id_for_2d_even_with_duplicate_names() {
    let id = uuid::Uuid::from_u128(0x101);
    let other = uuid::Uuid::from_u128(0x202);
    let mut authored = test_node_file(vec![
        test_node_2d(id, "Player", [0.0, 0.0]),
        test_node_2d(other, "Player", [9.0, 9.0]),
    ]);
    let live = test_node_file(vec![
        test_node_2d(other, "Player", [8.0, 8.0]),
        test_node_2d(id, "Player", [4.0, 5.0]),
    ]);

    overlay_live_transforms(&mut authored, &live);

    assert_eq!(
        authored.nodes[0].transform_2d.as_ref().unwrap().position,
        [4.0, 5.0]
    );
    assert_eq!(
        authored.nodes[1].transform_2d.as_ref().unwrap().position,
        [8.0, 8.0]
    );
}

#[test]
fn overlay_live_transforms_matches_by_id_for_3d() {
    let id = uuid::Uuid::from_u128(0x303);
    let mut authored = test_node_file(vec![test_node_3d(id, "Camera", [0.0, 0.0, 0.0])]);
    let live = test_node_file(vec![test_node_3d(id, "Camera", [1.0, 2.0, 3.0])]);

    overlay_live_transforms(&mut authored, &live);

    assert_eq!(
        authored.nodes[0].transform_3d.as_ref().unwrap().position,
        [1.0, 2.0, 3.0]
    );
}

fn audio_listener_host() -> (EditorHost, String) {
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
    descriptor.fields.push(FieldDescriptor::new(
        "targetEmitter",
        "Target Emitter",
        FieldType::ComponentRef {
            component_type: acacia_api_desc::DescriptorRef::new(
                DescriptorKey::new("acacia.audio.AudioEmitter").unwrap(),
            ),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    let mut emitter = ComponentDescriptor::new(
        DescriptorKey::new("acacia.audio.AudioEmitter").unwrap(),
        "AudioEmitter",
        "Audio Emitter",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut gain = FieldDescriptor::new("gain", "Gain", FieldType::F32);
    gain.default_value = Some(DescriptorValue::new(0.75));
    emitter.fields.push(gain);
    manifest.components.push(emitter);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Audio Core");
    let mut listener = toml::Table::new();
    listener.insert("volume".to_string(), toml::Value::Float(1.0));
    listener.insert(
        "targetEmitter".to_string(),
        toml::Value::String(node_id.clone()),
    );
    node.components
        .insert("AudioListener".to_string(), toml::Value::Table(listener));

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    (
        EditorHost::with_service(EditorService::from_state(state)),
        node_id,
    )
}

fn string_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a str {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_str)
        .expect("expected string field")
}

fn list_field<'a>(value: &'a EditorHostValue, name: &str) -> &'a [EditorHostValue] {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    let EditorHostValue::List(values) = fields.get(name).expect("expected list field") else {
        panic!("expected list field");
    };
    values
}

fn object_field_value<'a>(value: &'a EditorHostValue, name: &str) -> &'a EditorHostValue {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields.get(name).expect("expected object field")
}

fn object_has_field(value: &EditorHostValue, name: &str) -> bool {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields.contains_key(name)
}

fn f64_list<const N: usize>(values: [f64; N]) -> EditorHostValue {
    EditorHostValue::List(values.into_iter().map(EditorHostValue::F64).collect())
}

fn bool_field(value: &EditorHostValue, name: &str) -> bool {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_bool)
        .expect("expected bool field")
}

fn i64_field(value: &EditorHostValue, name: &str) -> i64 {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_i64)
        .expect("expected integer field")
}

fn f64_field(value: &EditorHostValue, name: &str) -> f64 {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_f64)
        .expect("expected number field")
}

fn u64_field(value: &EditorHostValue, name: &str) -> u64 {
    let EditorHostValue::Object(fields) = value else {
        panic!("expected object value");
    };
    fields
        .get(name)
        .and_then(EditorHostValue::as_u64)
        .expect("expected unsigned number field")
}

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
    assert_eq!(
        string_field(&value, "protocolVersion"),
        EDITOR_PROTOCOL_VERSION
    );
    assert_eq!(
        u64_field(&value, "schemaVersion"),
        EDITOR_ROUTE_SCHEMA_VERSION
    );
    assert_eq!(string_field(&value, "kind"), "command+value");
    let lifecycle = object_field_value(&value, "lifecycle");
    assert_eq!(string_field(lifecycle, "stability"), "stable");
    assert_eq!(string_field(lifecycle, "since"), "0.1.0");
    assert!(!bool_field(lifecycle, "deprecated"));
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
    let descriptor_src = include_str!("routes/descriptors.rs");
    let catalog_src = include_str!("routes/descriptors/catalog.rs");
    let contract_src = include_str!("routes/descriptors/contract.rs");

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
        "host_bool_field",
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
    let route_args_src = include_str!("route_args.rs");
    let render_route_args_src = include_str!("route_args/render.rs");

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
    let values_src = include_str!("values.rs");
    let command_values_src = include_str!("values/commands.rs");
    let snapshot_values_src = include_str!("values/snapshot.rs");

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
    let assets_src = include_str!("routes/descriptors/assets.rs");
    let browser_src = include_str!("routes/descriptors/assets/browser.rs");
    let creation_src = include_str!("routes/descriptors/assets/creation.rs");
    let editing_src = include_str!("routes/descriptors/assets/editing.rs");
    let ui_src = include_str!("routes/descriptors/assets/ui.rs");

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
            && string_field(descriptor, "protocolVersion") == EDITOR_PROTOCOL_VERSION
            && u64_field(descriptor, "schemaVersion") == EDITOR_ROUTE_SCHEMA_VERSION
    }));
    assert!(descriptors.iter().all(|descriptor| {
        let lifecycle = object_field_value(descriptor, "lifecycle");
        string_field(lifecycle, "stability") == "stable"
            && string_field(lifecycle, "since") == "0.1.0"
            && !bool_field(lifecycle, "deprecated")
            && object_has_field(lifecycle, "replacedBy")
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
    fields.insert("protocolVersion".to_string(), "1900-01-01".into());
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

#[test]
fn host_routes_session_from_service_snapshot() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.EditorApplication.Session",
    ));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "projectName"), "sample-project");
}

#[test]
fn headless_snapshot_reports_inspector_target_state() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-a", "A"), Node::new("node-b", "B")]);
    state.select_node("node-a");
    state.set_inspector_locked(true);
    state.set_inspector_debug(true);
    state.select_node("node-b");
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    let response = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "selectedNodeId"), "node-b");
    assert_eq!(string_field(&value, "inspectorTargetId"), "node-a");
    assert_eq!(string_field(&value, "inspectorTargetType"), "node");
    assert_eq!(i64_field(&value, "inspectorSelectionCount"), 1);
    assert!(bool_field(&value, "inspectorLocked"));
    assert!(bool_field(&value, "inspectorDebug"));
}

#[test]
fn headless_snapshot_reports_validation_diagnostics() {
    let mut state = EditorState::default();
    state.set_component_manifest(DescriptorManifest::new());
    let mut node = Node::new("player", "Player");
    node.components.insert(
        "SpriteRenderer2D".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    let response = host.dispatch(EditorHostRequest::value("Acacia.Editor.Headless.Snapshot"));

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(list_field(&value, "diagnostics").len(), 1);
    assert_eq!(list_field(&value, "nodeDiagnostics").len(), 1);
    assert_eq!(list_field(&value, "consoleEntries").len(), 1);
    let diagnostic = &list_field(&value, "nodeDiagnostics")[0];
    assert_eq!(
        string_field(diagnostic, "code"),
        "MissingComponentDescriptor"
    );
    assert_eq!(string_field(diagnostic, "nodeId"), "player");
    assert_eq!(string_field(diagnostic, "source"), "validation");
}

#[test]
fn console_route_filters_validation_diagnostics() {
    let mut state = EditorState::default();
    state.set_component_manifest(DescriptorManifest::new());
    state.report_info("Editor ready", "editor");
    let mut node = Node::new("player", "Player");
    node.components.insert(
        "SpriteRenderer2D".to_string(),
        toml::Value::Table(toml::Table::new()),
    );
    state.set_nodes(vec![node]);
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    let entries = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.GetEntries")
            .with_argument(
                "filter",
                object([
                    ("minimumLevel", "Warn".into()),
                    ("category", "validation".into()),
                    ("search", "SpriteRenderer2D".into()),
                ]),
            ),
    );

    assert!(entries.is_success());
    let Some(EditorHostValue::List(entries)) = entries.value else {
        panic!("expected console entry list");
    };
    assert_eq!(entries.len(), 1);
    assert_eq!(string_field(&entries[0], "level"), "Warn");
    assert_eq!(string_field(&entries[0], "source"), "validation");
    assert!(string_field(&entries[0], "message").contains("SpriteRenderer2D"));
}

#[test]
fn console_route_collapses_duplicate_entries_when_enabled() {
    let mut state = EditorState::default();
    state.report_warn("Repeated warning", "runtime");
    state.report_warn("Repeated warning", "runtime");
    state.report_warn("Other warning", "runtime");
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    let all = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
    ));
    let Some(EditorHostValue::List(all)) = all.value else {
        panic!("expected console entry list");
    };
    assert_eq!(all.len(), 3);

    let collapse = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Diagnostics.EditorConsole.SetCollapseEnabled")
            .with_argument("enabled", true.into()),
    );
    assert!(collapse.is_success());

    let collapsed = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Diagnostics.EditorConsole.GetEntries",
    ));
    let Some(EditorHostValue::List(collapsed)) = collapsed.value else {
        panic!("expected collapsed console entry list");
    };
    assert_eq!(collapsed.len(), 2);

    let expanded = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Diagnostics.EditorConsole.GetEntries")
            .with_argument("filter", object([("includeCollapsed", true.into())])),
    );
    let Some(EditorHostValue::List(expanded)) = expanded.value else {
        panic!("expected expanded console entry list");
    };
    assert_eq!(expanded.len(), 3);
}

#[test]
fn error_pause_pauses_play_mode_only_for_runtime_errors() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("play-warning-does-not-pause");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    host.set_play_backend(Box::new(LogPlayBackend::new(vec![PlayLog::new(
        PlayLogLevel::Warn,
        "warning",
        "play",
    )])));

    let enable = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled")
            .with_argument("enabled", true.into()),
    );
    assert!(enable.is_success());
    assert!(host
        .dispatch(EditorHostRequest::command(
            "Acacia.Editor.EditorApplication.EnterPlayMode",
        ))
        .is_success());
    assert!(host
        .dispatch(EditorHostRequest::command(
            "Acacia.Editor.EditorApplication.StepFrame",
        ))
        .is_success());
    let state = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.EditorApplication.PlayModeState",
    ));
    assert_eq!(
        state
            .value
            .and_then(|value| value.as_str().map(str::to_string)),
        Some("Playing".to_string())
    );

    let project_dir = temp.path().join("play-error-pauses");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    host.set_play_backend(Box::new(LogPlayBackend::new(vec![PlayLog::error(
        "runtime failed",
    )])));
    let enable = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Diagnostics.EditorConsole.SetErrorPauseEnabled")
            .with_argument("enabled", true.into()),
    );
    assert!(enable.is_success());
    assert!(host
        .dispatch(EditorHostRequest::command(
            "Acacia.Editor.EditorApplication.EnterPlayMode",
        ))
        .is_success());
    assert!(host
        .dispatch(EditorHostRequest::command(
            "Acacia.Editor.EditorApplication.StepFrame",
        ))
        .is_success());
    let state = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.EditorApplication.PlayModeState",
    ));
    assert_eq!(
        state
            .value
            .and_then(|value| value.as_str().map(str::to_string)),
        Some("Paused".to_string())
    );
}

#[test]
fn host_routes_world_document_surface() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let current = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.WorldDocument.Current",
    ));

    assert!(current.is_success());
    let document = current.value.unwrap();
    let document_id = string_field(&document, "id").to_string();
    assert_eq!(string_field(&document, "path"), document_id);
    assert_eq!(string_field(&document, "name"), "main");

    let path = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Path")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(path.value.unwrap().as_str(), Some(document_id.as_str()));

    let name = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Name")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(name.value.unwrap().as_str(), Some("main"));

    let dirty = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.IsDirty")
            .with_argument("id", document_id.clone().into()),
    );
    assert_eq!(dirty.value.unwrap().as_bool(), Some(false));

    let roots = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Roots")
            .with_argument("id", document_id.clone().into()),
    );
    let EditorHostValue::List(root_ids) = roots.value.unwrap() else {
        panic!("expected root node id list");
    };
    assert!(!root_ids.is_empty());

    let opened = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Open")
            .with_argument("path", document_id.clone().into()),
    );
    assert!(opened.is_success());
    let opened_document = opened.value.unwrap();
    assert_eq!(string_field(&opened_document, "id"), document_id);

    let new_document_path = "assets/worlds/new.acacia";
    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.New")
            .with_argument("path", new_document_path.into()),
    );
    assert!(created.is_success());
    let created_document = created.value.unwrap();
    assert_eq!(string_field(&created_document, "id"), new_document_path);
    assert_eq!(string_field(&created_document, "name"), "new");

    let stale_save = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Save")
            .with_argument("id", document_id.into()),
    );
    let error = stale_save.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("is not the active world document"));

    let closed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldDocument.Close")
            .with_argument("id", new_document_path.into()),
    );
    assert!(closed.is_success());

    let current_after_close = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.World.WorldDocument.Current",
    ));
    assert_eq!(current_after_close.value, Some(EditorHostValue::Null));

    let roots_after_close = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldDocument.Roots")
            .with_argument("id", new_document_path.into()),
    );
    assert_eq!(
        roots_after_close.error.unwrap().kind,
        EditorHostErrorKind::State
    );
}

#[test]
fn host_routes_import_asset_job_into_service() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let asset_path = project_dir.join("assets/custom/route.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "route").unwrap();

    let enqueue = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Service.Jobs.EnqueueImportAsset")
            .with_argument("path", "assets/custom/route.txt".into()),
    );
    let job_id = enqueue.value.unwrap().as_u64().unwrap();
    let run = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Service.Jobs.Run")
            .with_argument("id", job_id.into()),
    );

    assert!(run.is_success());
    assert!(host
        .service()
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/route.txt"
            && asset.lifecycle_state.label() == "Imported"));
}

#[test]
fn host_refresh_route_scan_only_then_import_stale() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/refresh.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "v1").unwrap();
    assert_eq!(
        service.import_asset("assets/custom/refresh.txt").status,
        EditorCommandStatus::Succeeded
    );
    let mut host = EditorHost::with_service(service);

    std::fs::write(&asset_path, "v2").unwrap();
    let scan = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh")
            .with_argument("options", object([("mode", "ScanOnly".to_string().into())])),
    );

    assert!(scan.is_success());
    let scan_value = scan.value.as_ref().expect("refresh returns counts");
    assert_eq!(i64_field(scan_value, "staleCount"), 1);
    assert_eq!(i64_field(scan_value, "importedCount"), 0);
    assert!(host
        .service()
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/refresh.txt"
            && asset.lifecycle_state.label() == "Import Stale"));

    let import = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh").with_argument(
            "options",
            object([("mode", "ImportStale".to_string().into())]),
        ),
    );

    assert!(import.is_success());
    let import_value = import.value.as_ref().expect("refresh returns counts");
    assert_eq!(i64_field(import_value, "staleCount"), 1);
    assert_eq!(i64_field(import_value, "importedCount"), 1);
    assert!(host
        .service()
        .snapshot()
        .assets
        .iter()
        .any(|asset| asset.path == "assets/custom/refresh.txt"
            && asset.lifecycle_state.label() == "Imported"));
}

#[test]
fn host_refresh_route_rejects_missing_or_unknown_mode() {
    let mut host = EditorHost::new();

    let missing = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Assets.EditorAssets.Refresh",
    ));
    assert_eq!(
        missing.error.expect("missing options fails").kind,
        EditorHostErrorKind::InvalidArguments
    );

    let unknown = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.Refresh").with_argument(
            "options",
            object([("mode", "AutoImport".to_string().into())]),
        ),
    );
    let error = unknown.error.expect("unknown mode fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("unknown asset refresh mode"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_element_field_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("element", "title".into())
            .with_argument("field", "text".into())
            .with_argument("value", "Health".into()),
    );
    assert!(edited.is_success());
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains(">Health</label>"));

    let readonly_id = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetElementField")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "title".into())
            .with_argument("field", "attr:data-acacia-id".into())
            .with_argument("value", "other".into()),
    );
    assert_eq!(
        readonly_id.error.unwrap().kind,
        EditorHostErrorKind::Validation
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_stylesheet_field_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let document_file = project_dir.join(&document_path);
    let stylesheet_file = document_file.parent().unwrap().join("theme.css");
    std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
    let markup = std::fs::read_to_string(&document_file).unwrap().replace(
        "<head>",
        "<head>\n<link rel=\"stylesheet\" href=\"theme.css\" />",
    );
    std::fs::write(&document_file, markup).unwrap();
    host.service_mut().refresh_assets();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStylesheetField")
            .with_argument("asset", asset_id.into())
            .with_argument("href", "theme.css".into())
            .with_argument("field", "decl:0:0".into())
            .with_argument("value", "#fff".into()),
    );

    assert!(edited.is_success());
    assert_eq!(
        std::fs::read_to_string(&stylesheet_file).unwrap(),
        ".root {\n  color: #fff;\n}\n"
    );
}

#[test]
fn host_routes_css_asset_stylesheet_field_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let stylesheet_file = project_dir.join("assets/ui/theme.css");
    std::fs::create_dir_all(stylesheet_file.parent().unwrap()).unwrap();
    std::fs::write(&stylesheet_file, ".root {\n  color: white;\n}\n").unwrap();
    host.service_mut().refresh_assets();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/theme.css")
        .expect("CSS asset should be imported")
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.CssAssets.SetStylesheetField")
            .with_argument("asset", asset_id.into())
            .with_argument("field", "decl:0:0".into())
            .with_argument("value", "#fff".into()),
    );

    assert!(edited.is_success());
    assert_eq!(
        std::fs::read_to_string(&stylesheet_file).unwrap(),
        ".root {\n  color: #fff;\n}\n"
    );
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_style_property_edit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.SetStyleProperty")
            .with_argument("asset", asset_id.into())
            .with_argument("element", "panel-root".into())
            .with_argument("property", "padding".into())
            .with_argument("value", "20px".into()),
    );

    assert!(edited.is_success());
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("#panel-root { padding: 20px; }"));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_template_insert_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let created = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.CreateUIDocument")
            .with_argument("name", "hud".into()),
    );
    assert!(created.is_success());
    let document_path = created.value.unwrap().as_str().unwrap().to_string();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == document_path)
        .unwrap()
        .id
        .clone();

    let inserted = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "button".into()),
    );
    assert!(inserted.is_success());
    assert_eq!(inserted.value.unwrap().as_str(), Some("button-2"));
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("data-acacia-id=\"button-2\""));
    assert!(markup.contains("class=\"acacia-ui-button\""));
    assert!(markup.contains(".acacia-ui-button"));

    let inserted_image = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "image".into()),
    );
    assert!(inserted_image.is_success());
    assert_eq!(inserted_image.value.unwrap().as_str(), Some("image"));
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains("data-acacia-id=\"image\""));
    assert!(markup.contains("class=\"acacia-ui-image\""));
    assert!(markup.contains(".acacia-ui-image"));

    let inserted_custom = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.UI.UIDocuments.InsertElementTemplate")
            .with_argument("asset", asset_id.clone().into())
            .with_argument("parent", "panel-root".into())
            .with_argument("template", "custom-widget".into()),
    );
    assert!(inserted_custom.is_success());
    assert_eq!(
        inserted_custom.value.unwrap().as_str(),
        Some("custom-widget")
    );
    let markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(markup.contains(
        "<custom-widget data-acacia-id=\"custom-widget\" id=\"custom-widget\"></custom-widget>"
    ));

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone_markup = std::fs::read_to_string(project_dir.join(&document_path)).unwrap();
    assert!(!undone_markup.contains("data-acacia-id=\"button-2\""));
    assert!(!undone_markup.contains("data-acacia-id=\"image\""));
    assert!(!undone_markup.contains("data-acacia-id=\"custom-widget\""));
}

#[cfg(feature = "editor-package-acacia-ui")]
#[test]
fn host_routes_ui_document_prepare_authoring_ids_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let document_path = project_dir.join("assets/ui/imported.html");
    std::fs::create_dir_all(document_path.parent().unwrap()).unwrap();
    std::fs::write(
        &document_path,
        "<!doctype html>\n<html><head><style>#play { background-image: url(\"play.png\"); }</style></head><body><div id=\"play\"><span>Play</span></div></body></html>\n",
    )
    .unwrap();
    service.register_asset("assets/ui/imported.html");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/ui/imported.html")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let prepared = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.UI.UIDocuments.PrepareAuthoringIds")
            .with_argument("asset", asset_id.into()),
    );
    assert!(prepared.is_success());
    let markup = std::fs::read_to_string(&document_path).unwrap();
    assert!(markup.contains("id=\"play\" data-acacia-id=\"play\""));
    assert!(markup.contains("<span data-acacia-id=\"span\">Play</span>"));
    assert!(markup.contains("url(\"play.png\")"));

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    let undone_markup = std::fs::read_to_string(&document_path).unwrap();
    assert!(!undone_markup.contains("data-acacia-id"));
}

#[test]
fn host_routes_asset_rename_delete_and_undo() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/player.txt");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "player").unwrap();
    service.register_asset("assets/custom/player.txt");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/custom/player.txt")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let renamed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Rename")
            .with_argument("id", asset_id.clone().into())
            .with_argument("newName", "hero.txt".into()),
    );
    assert!(renamed.is_success());
    assert!(project_dir.join("assets/custom/hero.txt").exists());

    let undone = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undone.is_success());
    assert!(project_dir.join("assets/custom/player.txt").exists());

    let deleted = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.EditorAssets.Delete")
            .with_argument("id", asset_id.into()),
    );
    assert!(deleted.is_success());
    assert!(!project_dir.join("assets/custom/player.txt").exists());
}

#[test]
fn host_routes_asset_preview_reports_image_dimensions() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let texture_dir = project_dir.join("assets/textures");
    std::fs::create_dir_all(&texture_dir).unwrap();
    let mut image = image::RgbaImage::new(17, 9);
    for pixel in image.pixels_mut() {
        *pixel = image::Rgba([255, 255, 255, 255]);
    }
    image.save(texture_dir.join("hero.png")).unwrap();
    service.register_asset("assets/textures/hero.png");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/textures/hero.png")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetPreview")
            .with_argument("id", asset_id.clone().into()),
    );

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "asset"), asset_id);
    assert_eq!(u64_field(&value, "width"), 17);
    assert_eq!(u64_field(&value, "height"), 9);
    assert_eq!(
        object_field_value(&value, "texture"),
        &EditorHostValue::Null
    );
}

#[test]
fn host_routes_asset_preview_fails_for_missing_image_source() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.register_asset("assets/textures/missing.png");
    let asset_id = service
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == "assets/textures/missing.png")
        .unwrap()
        .id
        .clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.EditorAssets.GetPreview")
            .with_argument("id", asset_id.into()),
    );

    let error = response.error.expect("missing source should be explicit");
    assert_eq!(error.kind, EditorHostErrorKind::Asset);
    assert!(error.message.contains("could not be read"));
}

#[test]
fn host_routes_world_node_rename_by_node_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Rename")
            .with_argument("node", root_id.clone().into())
            .with_argument("name", "Player".into()),
    );

    assert!(response.is_success());
    assert!(host
        .service()
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.id == root_id && node.name == "Player"));
}

#[test]
fn host_routes_world_node_reparent_by_node_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let root_id = service.snapshot().nodes[0].id.clone();
    service.create_node();
    let first_child = service.snapshot().selected_node_id.clone();
    service.select_node(&root_id);
    service.create_node();
    let second_child = service.snapshot().selected_node_id.clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.Reparent")
            .with_argument("node", second_child.clone().into())
            .with_argument("newParent", first_child.clone().into()),
    );

    assert!(response.is_success());
    assert!(host.service().snapshot().nodes.iter().any(|node| {
        node.id == second_child && node.parent_id.as_deref() == Some(first_child.as_str())
    }));
}

#[test]
fn host_reparent_requires_node_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.World.WorldNodes.Reparent",
    ));

    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

/// A `dimension = "general"` create option produces a top-level general node
/// (no parent, so no inheritance) that the snapshot reflects and that
/// serializes with no transform table of any kind.
#[test]
fn host_create_node_dimension_general_at_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    // Clear any default selection so the no-parent create lands at top level
    // instead of inheriting the 3D root's kind.
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Manager".to_string().into()),
                ("dimension", "general".to_string().into()),
            ]),
        ),
    );

    assert!(
        response.is_success(),
        "general create succeeds: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();

    // GetNode reflects the new node id at top level.
    let fetched = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetNode")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(fetched.is_success());
    let fetched_value = fetched.value.unwrap();
    assert_eq!(string_field(&fetched_value, "node"), node_id);
    assert!(matches!(
        object_field_value(&fetched_value, "parent"),
        EditorHostValue::Null
    ));

    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert_eq!(node.dimension(), NodeDimension::General);
    assert!(node.parent_id.is_none());
    // The saved node carries no transform table of any kind.
    let saved = node.to_node_data().expect("general node serializes");
    assert!(saved.transform_3d.is_none());
    assert!(saved.transform_2d.is_none());
    assert_eq!(saved.dimension.as_deref(), Some("general"));
}

/// A `dimension = "2d"` create option produces a top-level 2D node carrying a
/// `transform_2d` table.
#[test]
fn host_create_node_dimension_2d_at_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Sprite Root".to_string().into()),
                ("dimension", "2d".to_string().into()),
            ]),
        ),
    );

    assert!(response.is_success(), "2D create succeeds: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();

    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert_eq!(node.dimension(), NodeDimension::D2);
    let saved = node.to_node_data().expect("2D node serializes");
    assert!(saved.transform_2d.is_some());
    assert!(saved.transform_3d.is_none());
    assert_eq!(saved.dimension.as_deref(), Some("2d"));
}

/// Create a top-level node of an explicit kind and return its id. Clears the
/// default selection first so the create lands at top level rather than
/// inheriting the 3D root's kind.
fn create_top_level_node(host: &mut EditorHost, dimension: &str) -> String {
    host.service_mut().select_nodes(&[]);
    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([("dimension", dimension.to_string().into())]),
        ),
    );
    assert!(
        response.is_success(),
        "create {dimension} node: {response:?}"
    );
    response.value.unwrap().as_str().unwrap().to_string()
}

/// A nested `transform` object argument for the SetTransform2D route.
fn transform_2d_argument(position: [f64; 2], rotation: f64, scale: [f64; 2]) -> EditorHostValue {
    object([
        ("position", f64_list(position)),
        ("rotation", EditorHostValue::F64(rotation)),
        ("scale", f64_list(scale)),
    ])
}

/// A nested `transform` object argument for the SetTransform3D route.
fn transform_3d_argument(
    position: [f64; 3],
    rotation: [f64; 4],
    scale: [f64; 3],
) -> EditorHostValue {
    object([
        ("position", f64_list(position)),
        ("rotation", f64_list(rotation)),
        ("scale", f64_list(scale)),
    ])
}

fn f64_vec(value: &EditorHostValue, name: &str) -> Vec<f64> {
    list_field(value, name)
        .iter()
        .map(|item| item.as_f64().expect("numeric component"))
        .collect()
}

/// GetTransform2D on a 2D node returns the native planar shape: vec2
/// position, scalar rotation, and vec2 scale.
#[test]
fn host_get_transform_2d_node_returns_planar_values() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let node_id = create_top_level_node(&mut host, "2d");

    let set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_2d_argument([3.0, 4.0], 1.25, [2.0, 5.0]),
            ),
    );
    assert!(set.is_success(), "set 2D transform: {set:?}");

    let got = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform2D")
            .with_argument("node", node_id.into()),
    );
    let value = got.value.expect("2D node has a transform");
    assert_eq!(f64_vec(&value, "position"), vec![3.0, 4.0]);
    assert_eq!(f64_vec(&value, "scale"), vec![2.0, 5.0]);
    assert_eq!(f64_field(&value, "rotation"), 1.25);
}

/// GetTransform2D on a general node is a clean State error with the campaign's
/// no-transform phrasing -- a general node has no transform of any kind.
#[test]
fn host_get_transform_2d_general_node_errors() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let node_id = create_top_level_node(&mut host, "general");

    let got = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform2D")
            .with_argument("node", node_id.into()),
    );
    let error = got.error.expect("general node has no transform");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("a general node has no transform of any kind"),
        "phrasing: {}",
        error.message
    );
}

/// SetTransform2D on a 2D node writes `transform_2d` directly, serializes
/// without a 3D table, and is undoable through the shared World command path.
#[test]
fn host_set_transform_2d_node_writes_transform_2d_directly_and_is_undoable() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let node_id = create_top_level_node(&mut host, "2d");

    let set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_2d_argument([7.0, 8.0], 0.75, [3.0, 6.0]),
            ),
    );
    assert!(set.is_success(), "set 2D transform: {set:?}");

    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("node present");
    let transform_2d = node.transform_2d.clone().expect("2D node has transform_2d");
    assert_eq!(transform_2d.position, [7.0, 8.0]);
    assert_eq!(transform_2d.scale, [3.0, 6.0]);
    assert!((transform_2d.rotation - 0.75).abs() < 1.0e-5);

    let saved = node.to_node_data().expect("2D node serializes");
    assert!(saved.transform_2d.is_some());
    assert!(saved.transform_3d.is_none());

    // The edit is undoable through the shared EditorCommand::World path.
    let undo = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Undo.EditorUndo.Undo",
    ));
    assert!(undo.is_success(), "undo 2D transform: {undo:?}");
    let reverted = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("node present after undo");
    let reverted_2d = reverted.transform_2d.clone().unwrap_or_default();
    assert_eq!(reverted_2d.position, [0.0, 0.0]);
}

/// SetTransform2D on a general node is a clean State error and writes nothing --
/// no transform table is materialized on a marked-general node.
#[test]
fn host_set_transform_2d_general_node_errors_and_writes_nothing() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let node_id = create_top_level_node(&mut host, "general");

    let set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_2d_argument([1.0, 2.0], 0.0, [1.0, 1.0]),
            ),
    );
    let error = set.error.expect("general node rejects a transform");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(
        error
            .message
            .contains("a general node has no transform of any kind"),
        "phrasing: {}",
        error.message
    );

    // Nothing was written: the node still carries neither transform table.
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("node present");
    assert!(node.transform_2d.is_none());
    let saved = node.to_node_data().expect("general node serializes");
    assert!(saved.transform_2d.is_none());
    assert!(saved.transform_3d.is_none());
}

/// SetTransform3D then GetTransform3D on a 3D node returns the input that was
/// set without touching 2D storage.
#[test]
fn host_set_then_get_transform_3d_round_trips() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let node_id = create_top_level_node(&mut host, "3d");

    let half = std::f64::consts::FRAC_PI_6;
    let position = [1.5, -2.5, 9.0];
    let rotation = [0.0, 0.0, half.sin(), half.cos()];
    let scale = [4.0, 0.5, 2.0];
    let set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform3D")
            .with_argument("node", node_id.clone().into())
            .with_argument(
                "transform",
                transform_3d_argument(position, rotation, scale),
            ),
    );
    assert!(set.is_success(), "set 3D transform: {set:?}");

    let got = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", node_id.into()),
    );
    let value = got.value.expect("3D node has a transform");
    for (got_component, expected) in f64_vec(&value, "position").into_iter().zip(position) {
        assert!((got_component - expected).abs() < 1.0e-5);
    }
    for (got_component, expected) in f64_vec(&value, "rotation").into_iter().zip(rotation) {
        assert!((got_component - expected).abs() < 1.0e-5);
    }
    for (got_component, expected) in f64_vec(&value, "scale").into_iter().zip(scale) {
        assert!((got_component - expected).abs() < 1.0e-5);
    }
}

/// Dimension-specific transform routes reject the other transform-bearing
/// dimension instead of adapting the data.
#[test]
fn host_transform_routes_reject_wrong_dimension() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let node_2d = create_top_level_node(&mut host, "2d");
    let node_3d = create_top_level_node(&mut host, "3d");

    let get_3d_on_2d = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform3D")
            .with_argument("node", node_2d.clone().into()),
    );
    assert_eq!(
        get_3d_on_2d.error.expect("2D is not 3D").kind,
        EditorHostErrorKind::State
    );

    let set_2d_on_3d = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldNodes.SetTransform2D")
            .with_argument("node", node_3d.into())
            .with_argument(
                "transform",
                transform_2d_argument([1.0, 2.0], 0.0, [1.0, 1.0]),
            ),
    );
    assert_eq!(
        set_2d_on_3d.error.expect("3D is not 2D").kind,
        EditorHostErrorKind::State
    );

    let old_route = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.GetTransform")
            .with_argument("node", node_2d.into()),
    );
    assert_eq!(
        old_route.error.expect("old route is removed").kind,
        EditorHostErrorKind::MissingRoute
    );
}

/// An explicit `dimension = "3d"` under a general parent violates the edge rule
/// (a general parent accepts only general children) and is a clean command
/// failure rather than a silently broken edge.
#[test]
fn host_create_node_dimension_3d_under_general_parent_fails() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    // Create a top-level general parent first.
    let parent_response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([("dimension", "general".to_string().into())]),
        ),
    );
    let parent_id = parent_response.value.unwrap().as_str().unwrap().to_string();

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("parent", parent_id.clone().into()),
                ("dimension", "3d".to_string().into()),
            ]),
        ),
    );

    let error = response.error.expect("3D under general parent fails");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    // No node was attached under the general parent.
    assert!(!host
        .service()
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.parent_id.as_deref() == Some(parent_id.as_str())));
}

/// An unrecognized `dimension` value is a clean argument error that lists the
/// valid keys, not a silent fallback.
#[test]
fn host_create_node_unknown_dimension_is_invalid_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([("dimension", "invalid".to_string().into())]),
        ),
    );

    let error = response.error.expect("unknown dimension fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("general"));
    assert!(error.message.contains("2d"));
    assert!(error.message.contains("3d"));
}

/// Omitting `dimension` is a hard argument error. The route must not infer
/// from the parent or fall back to top-level 3D.
#[test]
fn host_create_node_absent_dimension_is_invalid_argument() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode")
            .with_argument("options", object([("name", "Solo".to_string().into())])),
    );

    let error = response.error.expect("missing dimension fails");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("dimension"));
}

/// Regression (live-found): the protocol is deterministic. A CreateNode with
/// the `parent` option ABSENT lands at the top level of the open node file
/// EVEN WHEN a node is selected — it never nests under the current selection
/// the way the in-process GUI shell does. (Each create selects the new node,
/// so a selection-dependent default silently nested back-to-back creates.)
#[test]
fn host_create_node_absent_parent_ignores_selection_and_lands_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    // Select an existing node; the route must still create at top level.
    let selected = service.snapshot().nodes[0].id.clone();
    service.select_node(&selected);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Detached".to_string().into()),
                ("dimension", "3d".to_string().into()),
            ]),
        ),
    );

    assert!(response.is_success(), "absent-parent create: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "absent parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

/// Same determinism guarantee for an explicit JSON `null` parent: it means
/// top level, never the current selection.
#[test]
fn host_create_node_null_parent_ignores_selection_and_lands_top_level() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let selected = service.snapshot().nodes[0].id.clone();
    service.select_node(&selected);
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Detached".to_string().into()),
                ("parent", EditorHostValue::Null),
                ("dimension", "3d".to_string().into()),
            ]),
        ),
    );

    assert!(response.is_success(), "null-parent create: {response:?}");
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "null parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

/// An explicit non-empty `parent` id still nests the new node under it (the
/// deterministic default only governs the absent/null case).
#[test]
fn host_create_node_explicit_parent_nests_under_it() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let parent_id = service.snapshot().nodes[0].id.clone();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("name", "Child".to_string().into()),
                ("parent", parent_id.clone().into()),
                ("dimension", "3d".to_string().into()),
            ]),
        ),
    );

    assert!(
        response.is_success(),
        "explicit-parent create: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("created node is in the snapshot");
    assert_eq!(node.parent_id.as_deref(), Some(parent_id.as_str()));
}

/// Regression (live-found): the create-edge failure reads as a CREATE error
/// and never leaks the transient new node id (it is rolled back and never
/// observable, so an agent that tried to GetNode it would 404). It must name
/// the parent id and both kinds, framed as "cannot create".
#[test]
fn host_create_node_edge_failure_says_create_and_hides_transient_id() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    service.select_nodes(&[]);
    let mut host = EditorHost::with_service(service);

    // A top-level general parent, then a 2D child under it (forbidden edge).
    let parent_response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([("dimension", "general".to_string().into())]),
        ),
    );
    let parent_id = parent_response.value.unwrap().as_str().unwrap().to_string();

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.World.WorldNodes.CreateNode").with_argument(
            "options",
            object([
                ("parent", parent_id.clone().into()),
                ("dimension", "2d".to_string().into()),
            ]),
        ),
    );

    let error = response.error.expect("2D under general parent fails");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    // Framed as a creation error that names the parent and both kinds.
    assert!(
        error.message.contains("cannot create"),
        "message frames a create, got: {}",
        error.message
    );
    assert!(
        error.message.contains(&parent_id)
            && error.message.contains("2D")
            && error.message.contains("General"),
        "message names the parent id and both kinds, got: {}",
        error.message
    );
    assert!(
        !error.message.contains("reparent"),
        "a create must not be phrased as a reparent, got: {}",
        error.message
    );
    // The transient new-node id is never observable: only the root and the
    // general parent exist, so no third id leaked into the message. (Assert
    // no extra node was attached under the general parent either.)
    assert!(!host
        .service()
        .snapshot()
        .nodes
        .iter()
        .any(|node| node.parent_id.as_deref() == Some(parent_id.as_str())));
}

/// Build a host whose project carries a saved node asset, returning the host,
/// the asset's project-relative path, and the tempdir guard (which the caller
/// must keep alive so the asset resolves off disk). Used by the instantiate
/// determinism tests below.
fn host_with_saved_node_asset() -> (EditorHost, String, tempfile::TempDir) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut service, _) = EditorService::create_project(&project_dir, None).unwrap();
    // A child node to capture as a reusable node asset.
    let (_, child_id) = service.create_node_with_options(
        Some("Reusable"),
        crate::state::NewNodeParent::TopLevel,
        None,
        NodeDimension::D3,
    );
    let child_id = child_id.expect("child node created");
    let mut host = EditorHost::with_service(service);
    let saved = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.NodeAssets.CreateNodeAsset")
            .with_argument("node", child_id.into())
            .with_argument("name", "Reusable".into()),
    );
    assert!(saved.is_success(), "save node asset: {saved:?}");
    let asset_path = saved.value.unwrap().as_str().unwrap().to_string();
    (host, asset_path, temp)
}

#[test]
fn host_route_edits_node_asset_node_field() {
    let (mut host, asset_path, temp) = host_with_saved_node_asset();
    let asset_id = host
        .service()
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == asset_path)
        .unwrap()
        .id
        .clone();
    let project_dir = temp.path().join("sample-project");
    let node_path = project_dir.join(&asset_path);
    let node_toml = acacia_node::read_node_file(&node_path).unwrap();
    let node_file: acacia_node::NodeFile = toml::from_str(&node_toml).unwrap();
    let node_id = node_file.nodes[0].id.to_string();

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Assets.NodeAssets.SetNodeField")
            .with_argument("asset", asset_id.into())
            .with_argument("node", node_id.into())
            .with_argument("field", "name".into())
            .with_argument("value", "Card QA".into()),
    );

    assert!(response.is_success(), "edit node asset field: {response:?}");
    let node_toml = acacia_node::read_node_file(&node_path).unwrap();
    let node_file: acacia_node::NodeFile = toml::from_str(&node_toml).unwrap();
    assert_eq!(node_file.nodes[0].name, "Card QA");
}

/// Regression (live-found): Instantiate is deterministic too. An absent
/// `parent` lands the new instance at the top level of the open node file,
/// independent of the current selection.
#[test]
fn host_instantiate_absent_parent_ignores_selection_and_lands_top_level() {
    let (mut host, asset_path, _temp) = host_with_saved_node_asset();
    // Select an existing node; instantiate must still land at top level.
    let selected = host.service().snapshot().nodes[0].id.clone();
    host.service_mut().select_node(&selected);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
            .with_argument("nodeAssetPath", asset_path.into()),
    );

    assert!(
        response.is_success(),
        "absent-parent instantiate: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("instance is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "absent parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

/// Same determinism guarantee for Instantiate with an explicit JSON `null`
/// parent.
#[test]
fn host_instantiate_null_parent_ignores_selection_and_lands_top_level() {
    let (mut host, asset_path, _temp) = host_with_saved_node_asset();
    let selected = host.service().snapshot().nodes[0].id.clone();
    host.service_mut().select_node(&selected);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.NodeAssets.Instantiate")
            .with_argument("nodeAssetPath", asset_path.into())
            .with_argument("parent", EditorHostValue::Null),
    );

    assert!(
        response.is_success(),
        "null-parent instantiate: {response:?}"
    );
    let node_id = response.value.unwrap().as_str().unwrap().to_string();
    let node = host
        .service()
        .snapshot()
        .nodes
        .into_iter()
        .find(|node| node.id == node_id)
        .expect("instance is in the snapshot");
    assert!(
        node.parent_id.is_none(),
        "null parent must land at top level regardless of selection, got {:?}",
        node.parent_id
    );
}

#[test]
fn host_routes_component_field_edit_by_entity_id() {
    let (mut host, node_id) = audio_listener_host();

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("node", node_id.clone().into())
            .with_argument("component", "AudioListener".into())
            .with_argument("field", "volume".into())
            .with_argument("value", "0.5".into()),
    );

    assert!(response.is_success());
    let volume = host
        .service()
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume")
        .unwrap()
        .value;
    assert_eq!(volume, "0.500");
}

#[test]
fn host_component_field_edit_requires_value_argument() {
    let (mut host, node_id) = audio_listener_host();

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.World.WorldInspector.SetComponentField")
            .with_argument("node", node_id.into())
            .with_argument("component", "AudioListener".into())
            .with_argument("field", "volume".into()),
    );

    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_routes_typed_inspector_schema_values_and_component_lifecycle() {
    let (mut host, node_id) = audio_listener_host();
    let listener_ref = object([
        ("stableId", "acacia.audio.AudioListener".into()),
        ("displayName", "Audio Listener".into()),
    ]);
    let emitter_ref = object([
        ("stableId", "acacia.audio.AudioEmitter".into()),
        ("displayName", "Audio Emitter".into()),
    ]);

    let schemas = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(schemas.is_success());
    let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
        panic!("expected schema list");
    };
    assert_eq!(schemas.len(), 1);
    assert_eq!(string_field(&schemas[0], "displayName"), "Audio Listener");
    let properties = list_field(&schemas[0], "properties");
    assert_eq!(string_field(&properties[0], "kind"), "Float");
    assert_eq!(string_field(&properties[1], "kind"), "Node");
    assert_eq!(
        string_field(&properties[1], "typeName"),
        "acacia.audio.AudioEmitter"
    );

    let value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", listener_ref.clone())
            .with_argument("path", "volume".into()),
    );
    assert!(value.is_success());
    assert_eq!(
        string_field(value.value.as_ref().unwrap(), "kind"),
        "Double"
    );
    assert_eq!(f64_field(value.value.as_ref().unwrap(), "doubleValue"), 1.0);

    let target_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", listener_ref.clone())
            .with_argument("path", "targetEmitter".into()),
    );
    assert!(target_value.is_success());
    let target_value = target_value.value.as_ref().unwrap();
    assert_eq!(string_field(target_value, "kind"), "Node");
    assert_eq!(string_field(target_value, "nodeValue"), node_id);
    assert_eq!(
        string_field(target_value, "typeName"),
        "acacia.audio.AudioEmitter"
    );

    let clear_target = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", listener_ref)
            .with_argument("path", "targetEmitter".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Node".into()),
                    ("nodeValue", String::new().into()),
                    ("typeName", "ignored.by.edit.transport".into()),
                ]),
            ),
    );
    assert!(clear_target.is_success());

    let attachable = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableComponents")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(attachable.is_success());
    let EditorHostValue::List(attachable) = attachable.value.unwrap() else {
        panic!("expected attachable list");
    };
    assert!(attachable
        .iter()
        .any(|schema| string_field(schema, "displayName") == "Audio Emitter"));

    let attached = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachComponent")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone()),
    );
    assert!(attached.is_success());

    let edited = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone())
            .with_argument("path", "gain".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Double".into()),
                    ("doubleValue", EditorHostValue::F64(0.5)),
                ]),
            ),
    );
    assert!(edited.is_success());
    let edited_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone())
            .with_argument("path", "gain".into()),
    );
    assert_eq!(
        f64_field(edited_value.value.as_ref().unwrap(), "doubleValue"),
        0.5
    );

    let reset = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.ResetComponent")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone()),
    );
    assert!(reset.is_success());
    let reset_value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref.clone())
            .with_argument("path", "gain".into()),
    );
    assert_eq!(
        f64_field(reset_value.value.as_ref().unwrap(), "doubleValue"),
        0.75
    );

    let context = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.Inspect")
            .with_argument("node", node_id.clone().into()),
    );
    assert!(context.is_success());
    assert_eq!(
        list_field(context.value.as_ref().unwrap(), "nodes").len(),
        1
    );
    assert_eq!(
        list_field(context.value.as_ref().unwrap(), "components").len(),
        2
    );

    let removed = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.RemoveComponent")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", emitter_ref),
    );
    assert!(removed.is_success());
    let schemas = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
            .with_argument("node", node_id.into()),
    );
    let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
        panic!("expected schema list");
    };
    assert!(!schemas
        .iter()
        .any(|schema| string_field(schema, "displayName") == "Audio Emitter"));
}

fn host_reference_dynamic_field(
    name: &str,
    kind: DynamicFieldKind,
    element_tag: u8,
    element_layout: Vec<AggregateLeaf>,
) -> DynamicFieldEntry {
    DynamicFieldEntry {
        replication: Default::default(),
        kind,
        element_tag,
        key_tag: 0,
        value_tag: 0,
        name: name.to_string(),
        aliases: Vec::new(),
        element_layout,
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

fn host_reference_metadata(
    implementer_name: &str,
    implementer_id: u64,
) -> SerializedReferenceEditorMetadata {
    let targets = host_reference_dynamic_field(
        "targets",
        DynamicFieldKind::Array,
        FIELD_TAG_REFERENCE_RID,
        Vec::new(),
    );
    let aggregate_targets = host_reference_dynamic_field(
        "aggregate_targets",
        DynamicFieldKind::Array,
        DYNAMIC_TAG_AGGREGATE,
        vec![
            AggregateLeaf {
                path: "Holder.Target".to_string(),
                tag: FIELD_TAG_REFERENCE_RID,
                aliases: Vec::new(),
            },
            AggregateLeaf {
                path: "Weight".to_string(),
                tag: 1,
                aliases: Vec::new(),
            },
        ],
    );
    let empty = toml::Value::Array(Vec::new());
    let owner_name = "Game.Owner";
    let owner_type_id = xxhash_rust::xxh64::xxh64(owner_name.as_bytes(), 0);
    let label =
        host_reference_dynamic_field("Label", DynamicFieldKind::Array, DYNAMIC_TAG_U8, Vec::new());
    let label_default = toml::Value::Array(vec![toml::Value::Integer(7), toml::Value::Integer(8)]);
    let resource = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![FieldBlobEntry {
                network_schema_id: 0,
                type_id: owner_type_id,
                layout_fingerprint: 0,
                type_aliases: Vec::new(),
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "target".to_string(),
                    aliases: Vec::new(),
                }],
                dynamic_fields: vec![targets.clone(), aggregate_targets.clone()],
                default_blob: vec![0; 8],
                dynamic_defaults: vec![
                    DynamicFieldDefault {
                        name: targets.name.clone(),
                        bytes: dynamic_toml_to_binary(&empty, &targets).unwrap(),
                    },
                    DynamicFieldDefault {
                        name: aggregate_targets.name.clone(),
                        bytes: dynamic_toml_to_binary(&empty, &aggregate_targets).unwrap(),
                    },
                ],
            }],
            reference_types: vec![ReferenceTypeEntry {
                full_name: implementer_name.to_string(),
                factory_eligible: true,
                field_blob: FieldBlobEntry {
                    network_schema_id: 0,
                    type_id: implementer_id,
                    layout_fingerprint: 0,
                    type_aliases: Vec::new(),
                    blob_size: 3,
                    blob_alignment: 1,
                    fields: ["A", "B", "C"]
                        .into_iter()
                        .enumerate()
                        .map(|(offset, name)| FieldEntry {
                            replication: Default::default(),
                            type_tag: DYNAMIC_TAG_U8,
                            ecs_offset: offset as u16,
                            name: name.to_string(),
                            aliases: Vec::new(),
                        })
                        .collect(),
                    dynamic_fields: vec![label.clone()],
                    default_blob: vec![4, 5, 6],
                    dynamic_defaults: vec![DynamicFieldDefault {
                        name: label.name.clone(),
                        bytes: dynamic_toml_to_binary(&label_default, &label).unwrap(),
                    }],
                },
            }],
            reference_contracts: vec![FieldMapReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![FieldMapReferenceImplementer {
                    full_name: implementer_name.to_string(),
                    type_id: implementer_id,
                }],
            }],
            reference_bindings: vec![
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id,
                    field_name: "target".to_string(),
                    role: ReferenceFieldRole::Fixed,
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id,
                    field_name: "targets".to_string(),
                    role: ReferenceFieldRole::Dynamic {
                        role: DynamicReferenceRole::Element,
                        aggregate_path: None,
                    },
                    contract_id: ReferenceContractId(0),
                },
                ReferenceBinding {
                    owner_kind: SerializedTypeOwnerKind::Script,
                    owner_type_id,
                    field_name: "aggregate_targets".to_string(),
                    role: ReferenceFieldRole::Dynamic {
                        role: DynamicReferenceRole::Element,
                        aggregate_path: Some("Holder.Target".to_string()),
                    },
                    contract_id: ReferenceContractId(0),
                },
            ],
        })
        .unwrap(),
    );
    SerializedReferenceEditorMetadata::from_field_map(&resource)
}

#[test]
fn host_exposes_closed_reference_picker_and_distinguishes_rid_from_type_id() {
    let implementer_name = "Game.EnemyTarget";
    let implementer_id = xxhash_rust::xxh64::xxh64(implementer_name.as_bytes(), 0);
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("script://GameAssembly/Game.Owner").unwrap(),
        "Owner",
        "Owner",
        ComponentCategory::Scripting,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(FieldDescriptor::new(
        "target",
        "Target",
        FieldType::Reference {
            contract: ReferenceContract {
                declared_type: "Game.ITarget".to_string(),
                implementers: vec![ReferenceImplementer {
                    full_name: implementer_name.to_string(),
                    type_id: implementer_id,
                }],
            },
        },
    ));
    let reference_type = FieldType::Reference {
        contract: ReferenceContract {
            declared_type: "Game.ITarget".to_string(),
            implementers: vec![ReferenceImplementer {
                full_name: implementer_name.to_string(),
                type_id: implementer_id,
            }],
        },
    };
    descriptor.fields.push(FieldDescriptor::new(
        "targets",
        "Targets",
        FieldType::Array {
            element: Box::new(reference_type.clone()),
        },
    ));
    descriptor.fields.push(FieldDescriptor::new(
        "aggregate_targets",
        "Aggregate Targets",
        FieldType::Array {
            element: Box::new(FieldType::Table {
                fields: vec![
                    FieldDescriptor::new(
                        "Holder",
                        "Holder",
                        FieldType::Table {
                            fields: vec![FieldDescriptor::new("Target", "Target", reference_type)],
                        },
                    ),
                    FieldDescriptor::new("Weight", "Weight", FieldType::I32),
                ],
            }),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Reference Owner");
    node.components.insert(
        "Owner".to_string(),
        toml::Value::Table(toml::Table::from_iter([
            ("target".to_string(), toml::Value::Integer(0)),
            (
                "targets".to_string(),
                toml::Value::Array(vec![toml::Value::Integer(0)]),
            ),
            (
                "aggregate_targets".to_string(),
                toml::Value::Array(vec![toml::Value::Table(toml::Table::from_iter([
                    (
                        "Holder".to_string(),
                        toml::Value::Table(toml::Table::from_iter([(
                            "Target".to_string(),
                            toml::Value::Integer(0),
                        )])),
                    ),
                    ("Weight".to_string(), toml::Value::Integer(9)),
                ]))]),
            ),
        ])),
    );
    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_reference_editor_metadata(host_reference_metadata(implementer_name, implementer_id));
    state.set_nodes(vec![node]);
    let mut host = EditorHost::with_service(EditorService::from_state(state));

    let schemas = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetComponentSchemas")
            .with_argument("node", node_id.clone().into()),
    );
    let EditorHostValue::List(schemas) = schemas.value.unwrap() else {
        panic!("expected schema list");
    };
    let property = &list_field(&schemas[0], "properties")[0];
    assert_eq!(string_field(property, "kind"), "Object");
    assert_eq!(string_field(property, "typeName"), "Game.ITarget");
    assert!(!bool_field(property, "isReadOnly"));
    assert!(bool_field(property, "isNullable"));
    let options = list_field(property, "options");
    assert_eq!(options.len(), 2);
    assert_eq!(string_field(&options[0], "displayName"), "None");
    assert_eq!(u64_field(&options[0], "typeId"), 0);
    let null_selection = object_field_value(&options[0], "value");
    assert_eq!(string_field(null_selection, "kind"), "ReferenceType");
    assert_eq!(u64_field(null_selection, "typeId"), 0);
    let option = &options[1];
    assert_eq!(string_field(option, "displayName"), "EnemyTarget");
    assert_eq!(string_field(option, "fullName"), implementer_name);
    assert_eq!(u64_field(option, "typeId"), implementer_id);
    let type_selection = object_field_value(option, "value");
    assert_eq!(string_field(type_selection, "kind"), "ReferenceType");
    assert_eq!(u64_field(type_selection, "typeId"), implementer_id);

    let owner_ref = object([
        (
            "stableId",
            "script://GameAssembly/Game.Owner".to_string().into(),
        ),
        ("displayName", "Owner".into()),
    ]);
    let value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into()),
    );
    let value = value.value.unwrap();
    assert_eq!(string_field(&value, "kind"), "Reference");
    assert_eq!(u64_field(&value, "referenceId"), 0);
    assert!(matches!(
        object_field_value(&value, "concreteTypeId"),
        EditorHostValue::Null
    ));
    assert_eq!(string_field(&value, "typeName"), "Game.ITarget");

    let ambiguous = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "Reference".into()),
                    ("referenceId", implementer_id.into()),
                ]),
            ),
    );
    let error = ambiguous
        .error
        .expect("a RID-shaped value must not be treated as a type selection");
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("referenceId is a RID"));

    let invalid_type = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "ReferenceType".into()),
                    ("typeId", EditorHostValue::U64(42)),
                ]),
            ),
    );
    let error = invalid_type
        .error
        .expect("a contract-external type ID must fail");
    assert_eq!(error.kind, EditorHostErrorKind::State);
    assert!(error.message.contains("is not an implementer"));
    assert!(host.service().snapshot().nodes[0].refs.is_empty());

    let created = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "ReferenceType".into()),
                    ("typeId", implementer_id.into()),
                ]),
            ),
    );
    assert!(created.is_success(), "{:?}", created.error);
    let snapshot = host.service().snapshot();
    let node = snapshot
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap();
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(1)
    );
    let entry = node.refs.get(1).unwrap();
    assert_eq!(entry.type_id(), implementer_id);
    assert_eq!(entry.fixed(), &[4, 5, 6]);
    assert_eq!(entry.dynamic()["Label"], [2, 0, 0, 0, 7, 8]);

    let value = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
            .with_argument("node", node_id.clone().into())
            .with_argument("componentType", owner_ref.clone())
            .with_argument("path", "target".into()),
    );
    let value = value.value.unwrap();
    assert_eq!(u64_field(&value, "referenceId"), 1);
    assert_eq!(u64_field(&value, "concreteTypeId"), implementer_id);

    for (path, expected_rid) in [
        ("targets[0]", 2_u64),
        ("aggregate_targets[0].Holder.Target", 3_u64),
    ] {
        let edited = host.dispatch(
            EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", owner_ref.clone())
                .with_argument("path", path.into())
                .with_argument(
                    "value",
                    object([
                        ("kind", "ReferenceType".into()),
                        ("typeId", implementer_id.into()),
                    ]),
                ),
        );
        assert!(edited.is_success(), "{path}: {:?}", edited.error);
        let value = host.dispatch(
            EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetValue")
                .with_argument("node", node_id.clone().into())
                .with_argument("componentType", owner_ref.clone())
                .with_argument("path", path.into()),
        );
        assert!(value.is_success(), "{path}: {:?}", value.error);
        let value = value.value.unwrap();
        assert_eq!(u64_field(&value, "referenceId"), expected_rid);
        assert_eq!(u64_field(&value, "concreteTypeId"), implementer_id);
    }
    assert_eq!(
        host.service().snapshot().nodes[0].components["Owner"]["aggregate_targets"][0]["Weight"]
            .as_integer(),
        Some(9)
    );

    let cleared = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.SetValue")
            .with_argument("node", node_id.into())
            .with_argument("componentType", owner_ref)
            .with_argument("path", "target".into())
            .with_argument(
                "value",
                object([
                    ("kind", "ReferenceType".into()),
                    ("typeId", EditorHostValue::U64(0)),
                ]),
            ),
    );
    assert!(cleared.is_success(), "{:?}", cleared.error);
    let node = &host.service().snapshot().nodes[0];
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(0)
    );
    assert_eq!(
        node.refs.len(),
        2,
        "null collects the direct field's now-unreachable entry"
    );
}

#[test]
fn host_routes_launcher_open_project_and_recents() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let recents = temp.path().join("recents.toml");
    let launcher = LauncherService::with_recents_path(&recents);
    launcher.create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_parts(EditorService::new(), launcher);

    let opened = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    let recents_response = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Launcher.Launcher.RecentProjects",
    ));

    assert!(opened.is_success());
    assert_eq!(host.service().snapshot().project_name, "sample-project");
    let Some(EditorHostValue::List(recents)) = recents_response.value else {
        panic!("expected recent project list");
    };
    assert_eq!(recents.len(), 1);
}

fn audio_listener_manifest() -> DescriptorManifest {
    let mut descriptor = ComponentDescriptor::new(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(FieldDescriptor::new("volume", "Volume", FieldType::F32));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    manifest
}

/// The shell installs the built-in manifest once, but `OpenProject` replaces
/// the service wholesale. This proves the host re-applies the retained
/// manifest to the freshly opened service: a node carrying `AudioListener`
/// must render as the typed "Audio Listener / Volume" group rather than
/// degrading to raw rows.
#[test]
fn host_reapplies_component_manifest_after_open_project() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");

    // Author a project on disk whose startup world's root node carries an
    // AudioListener component, then persist it.
    let mut authoring = EditorState::default();
    crate::project::create_project_into_state(&mut authoring, &project_dir, None).unwrap();
    let mut nodes = authoring.snapshot().nodes;
    let mut listener = toml::Table::new();
    listener.insert("volume".to_string(), toml::Value::Float(0.25));
    nodes[0]
        .components
        .insert("AudioListener".to_string(), toml::Value::Table(listener));
    authoring.set_nodes(nodes);
    crate::project::save_project_world_from_state(&mut authoring).unwrap();

    // Fresh host with the manifest installed, then open the authored project.
    let recents = temp.path().join("recents.toml");
    let mut host = EditorHost::with_parts(
        EditorService::new(),
        LauncherService::with_recents_path(&recents),
    );
    host.set_component_manifest(audio_listener_manifest());

    let opened = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(opened.is_success());

    // Select the loaded root node and confirm the typed component group.
    let root_id = host.service().snapshot().nodes[0].id.clone();
    host.service_mut().select_node(&root_id);
    let typed = host
        .service()
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.group == "Audio Listener" && field.name == "Volume");
    assert!(
        typed.is_some(),
        "manifest must be re-applied after open so AudioListener renders typed"
    );
}

#[test]
fn host_engine_packages_routes_list_and_write_requested_packages() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-routes");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let listed = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Packages.EnginePackages.GetPackages",
    ));
    assert!(listed.is_success(), "GetPackages failed: {listed:?}");
    let EditorHostValue::Object(fields) = listed.value.unwrap() else {
        panic!("GetPackages should return an object");
    };
    let EditorHostValue::List(enabled) = fields.get("enabled").unwrap() else {
        panic!("enabled should be a list");
    };
    assert!(
        enabled
            .iter()
            .any(|value| value.as_str() == Some("acacia-core")),
        "resolved package list must include required core package"
    );
    assert!(
        !enabled
            .iter()
            .any(|value| value.as_str() == Some("acacia-editor")),
        "project package list must not include editor tooling package"
    );

    let set = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument(
                "enabled",
                EditorHostValue::List(vec!["acacia-ui".into(), "acacia-render2d".into()]),
            ),
    );
    assert!(set.is_success(), "SetEnabled failed: {set:?}");
    let manifest = std::fs::read_to_string(project_dir.join("acacia.toml")).unwrap();
    assert!(manifest.contains(r#""acacia-ui""#));
    assert!(manifest.contains(r#""acacia-render2d""#));
    assert!(!manifest.contains("[plugins]"));
}

#[test]
fn host_engine_packages_set_rejects_required_engine_package() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("package-required");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Packages.EnginePackages.SetEnabled")
            .with_argument("enabled", EditorHostValue::List(vec!["acacia-core".into()])),
    );

    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_reports_missing_routes_and_bad_arguments() {
    let mut host = EditorHost::new();

    let missing = host.dispatch(EditorHostRequest::command("missing.route"));
    assert_eq!(
        missing.error.unwrap().kind,
        EditorHostErrorKind::MissingRoute
    );

    let invalid = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Assets.EditorAssets.Import",
    ));
    assert_eq!(
        invalid.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_reports_script_reload_state_policy_and_lock() {
    let mut host = EditorHost::new();

    let initial = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(initial.is_success());
    let initial_value = initial.value.as_ref().expect("state value");
    assert_eq!(string_field(initial_value, "state"), "Idle");
    assert_eq!(string_field(initial_value, "policy"), "ReloadAndContinue");
    assert!(!bool_field(initial_value, "locked"));

    let locked = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Scripting.LockScriptReload",
    ));
    assert!(locked.is_success());
    let after_lock = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(bool_field(
        after_lock.value.as_ref().expect("state value"),
        "locked"
    ));

    let unlocked = host.dispatch(EditorHostRequest::command(
        "Acacia.Editor.Scripting.UnlockScriptReload",
    ));
    assert!(unlocked.is_success());
    let after_unlock = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Scripting.ScriptReloadState",
    ));
    assert!(!bool_field(
        after_unlock.value.as_ref().expect("state value"),
        "locked"
    ));
}

#[test]
fn host_script_change_policy_accepts_only_v1_names() {
    let mut host = EditorHost::new();

    let accepted = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Scripting.SetScriptChangePolicy")
            .with_argument("policy", "ReloadAfterPlay".into()),
    );
    assert!(accepted.is_success());
    let value = accepted.value.as_ref().expect("policy value");
    assert_eq!(string_field(value, "policy"), "ReloadAfterPlay");

    let rejected = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Scripting.SetScriptChangePolicy")
            .with_argument("policy", "reload_after_play".into()),
    );
    assert_eq!(
        rejected.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[cfg(feature = "editor-package-acacia-render")]
#[test]
fn host_lists_builtin_importer_descriptors() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let launcher = LauncherService::new();
    launcher.create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_parts(EditorService::new(), launcher);

    let opened = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Launcher.Launcher.OpenProject")
            .with_argument("path", project_dir.display().to_string().into()),
    );
    assert!(opened.is_success());

    let response = host.dispatch(EditorHostRequest::value(
        "Acacia.Editor.Assets.AssetImporterRegistry.GetImporters",
    ));

    let Some(EditorHostValue::List(importers)) = response.value else {
        panic!("expected importer list");
    };
    assert!(importers
        .iter()
        .any(|value| string_field(value, "id") == "copy"));
    assert!(importers
        .iter()
        .any(|value| string_field(value, "id") == "image"));
    assert!(importers
        .iter()
        .all(|value| !string_field(value, "displayName").contains("fallback")));
}

#[test]
fn host_commits_managed_import_outputs_to_project_assets() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let asset_path = project_dir.join("assets/custom/sample.managed");
    std::fs::create_dir_all(asset_path.parent().unwrap()).unwrap();
    std::fs::write(&asset_path, "managed").unwrap();
    let mut host = EditorHost::with_service(service);
    let asset_id = "11111111-1111-4111-8111-111111111111";

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.ManagedAssetImporter.Commit").with_argument(
            "outputs",
            EditorHostValue::List(vec![object([
                ("asset", asset_id.into()),
                ("path", "assets/custom/sample.managed".into()),
                ("typeName", "ManagedSample".into()),
            ])]),
        ),
    );

    assert!(response.is_success());
    assert_eq!(response.value, Some(asset_id.into()));
    assert!(host.service().snapshot().assets.iter().any(|asset| {
        asset.id == asset_id
            && asset.path == "assets/custom/sample.managed"
            && asset.kind == "ManagedSample"
    }));
}

#[test]
fn host_rejects_managed_import_batch_without_partial_commit() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let first_path = project_dir.join("assets/custom/first.managed");
    let second_path = project_dir.join("assets/custom/second.managed");
    std::fs::create_dir_all(first_path.parent().unwrap()).unwrap();
    std::fs::write(&first_path, "first").unwrap();
    std::fs::write(&second_path, "second").unwrap();
    let mut host = EditorHost::with_service(service);

    let response = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Assets.ManagedAssetImporter.Commit").with_argument(
            "outputs",
            EditorHostValue::List(vec![
                object([
                    ("asset", "11111111-1111-4111-8111-111111111111".into()),
                    ("path", "assets/custom/first.managed".into()),
                    ("typeName", "ManagedSample".into()),
                ]),
                object([
                    ("asset", "not-an-asset-id".into()),
                    ("path", "assets/custom/second.managed".into()),
                    ("typeName", "ManagedSample".into()),
                ]),
            ]),
        ),
    );

    assert!(!response.is_success());
    assert!(host.service().snapshot().assets.iter().all(|asset| {
        asset.path != "assets/custom/first.managed" && asset.path != "assets/custom/second.managed"
    }));
}

fn script_attach_host() -> (EditorHost, String) {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    state.set_script_behavior_manifest(
        vec![crate::state::ScriptBehaviorEntry {
            full_name: "Game.SampleBehaviour".to_string(),
            simple_name: "SampleBehaviour".to_string(),
            type_id: 1,
            callback_mask: 0,
            dimension: crate::state::ScriptDimension::General,
            fields: Vec::new(),
        }],
        None,
    );
    (
        EditorHost::with_service(EditorService::from_state(state)),
        node_id,
    )
}

#[test]
fn host_attaches_and_detaches_scripts_over_routes() {
    let (mut host, node_id) = script_attach_host();

    let available = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableScripts")
            .with_argument("node", node_id.clone().into()),
    );
    let Some(EditorHostValue::List(scripts)) = available.value else {
        panic!("expected script list");
    };
    assert_eq!(
        scripts,
        vec![EditorHostValue::String("Game.SampleBehaviour".into())]
    );

    let attach = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachScript")
            .with_argument("node", node_id.clone().into())
            .with_argument("script", "Game.SampleBehaviour".into()),
    );
    assert!(attach.is_success(), "attach failed: {:?}", attach.error);
    assert!(host
        .service()
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap()
        .scripts
        .contains_key("Game.SampleBehaviour"));

    // The script no longer appears as attachable once attached.
    let available = host.dispatch(
        EditorHostRequest::value("Acacia.Editor.Inspection.Inspector.GetAttachableScripts")
            .with_argument("node", node_id.clone().into()),
    );
    let Some(EditorHostValue::List(scripts)) = available.value else {
        panic!("expected script list");
    };
    assert!(scripts.is_empty());

    let detach = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.DetachScript")
            .with_argument("node", node_id.clone().into())
            .with_argument("script", "Game.SampleBehaviour".into()),
    );
    assert!(detach.is_success(), "detach failed: {:?}", detach.error);
    assert!(!host
        .service()
        .snapshot()
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .unwrap()
        .scripts
        .contains_key("Game.SampleBehaviour"));
}

#[test]
fn host_attach_script_requires_script_argument() {
    let (mut host, node_id) = script_attach_host();
    let response = host.dispatch(
        EditorHostRequest::command("Acacia.Editor.Inspection.Inspector.AttachScript")
            .with_argument("node", node_id.into()),
    );
    assert_eq!(
        response.error.unwrap().kind,
        EditorHostErrorKind::InvalidArguments
    );
}

#[test]
fn host_dispatches_serialized_json_requests() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (service, _) = EditorService::create_project(&project_dir, None).unwrap();
    let mut host = EditorHost::with_service(service);
    let request = serde_json::to_string(&EditorHostRequest::value(
        "Acacia.Editor.EditorApplication.Session",
    ))
    .unwrap();

    let response_json = host.dispatch_json(&request);
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    assert!(response.is_success());
    let value = response.value.unwrap();
    assert_eq!(string_field(&value, "projectName"), "sample-project");
}

#[test]
fn host_serialized_dispatch_reports_bad_payloads() {
    let mut host = EditorHost::new();

    let response_json = host.dispatch_json("{");
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    let error = response.error.unwrap();
    assert_eq!(error.kind, EditorHostErrorKind::InvalidArguments);
    assert!(error.message.contains("Invalid editor host request JSON"));
}

#[test]
fn host_c_abi_dispatches_json_requests() {
    let host = acacia_editor_host_create();
    let request = serde_json::to_string(&EditorHostRequest::value(
        "Acacia.Editor.EditorApplication.PlayModeState",
    ))
    .unwrap();

    let response_json = unsafe {
        let buffer = acacia_editor_host_dispatch_json(host, request.as_ptr(), request.len());
        let bytes = std::slice::from_raw_parts(buffer.ptr, buffer.len);
        let response = std::str::from_utf8(bytes).unwrap().to_string();
        acacia_editor_host_free_buffer(buffer);
        acacia_editor_host_destroy(host);
        response
    };
    let response: EditorHostResponse = serde_json::from_str(&response_json).unwrap();

    assert_eq!(response.value, Some("Edit".into()));
}
