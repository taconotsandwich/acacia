use super::*;

use super::node_validation::validate_node_name;
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, FieldDescriptor,
    FieldId, ReferenceContract, ReferenceImplementer,
};
use acacia_node::{NodeData, SerializedReferenceEntry, SerializedReferenceTable};
use acacia_scripting_core::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DynamicFieldDefault,
    DynamicFieldEntry, DynamicFieldKind, DynamicReferenceRole, FIELD_TAG_REFERENCE_RID,
    FieldBlobEntry, FieldEntry, FieldMapMetadata, FieldMapResource, ReferenceBinding,
    ReferenceContract as FieldMapReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer as FieldMapReferenceImplementer, ReferenceTypeEntry,
    SerializedTypeOwnerKind, dynamic_binary_to_value, dynamic_value_to_binary,
    seal_field_map_metadata_layout_fingerprints,
};
use uuid::Uuid;

#[path = "architecture.rs"]
mod architecture;
#[path = "arrays.rs"]
mod arrays;
#[path = "canonical_instances.rs"]
mod canonical_instances;
#[path = "component_fields.rs"]
mod component_fields;
#[path = "component_rows.rs"]
mod component_rows;
#[path = "diagnostics.rs"]
mod diagnostics;
#[path = "dimension_placement.rs"]
mod dimension_placement;
#[path = "dimensions.rs"]
mod dimensions;
#[path = "dimensions_general.rs"]
mod dimensions_general;
#[path = "direct_reference.rs"]
mod direct_reference;
#[path = "document_state.rs"]
mod document_state;
#[path = "duplication.rs"]
mod duplication;
#[path = "field_hints.rs"]
mod field_hints;
#[path = "field_paths.rs"]
mod field_paths;
#[path = "general_nodes.rs"]
mod general_nodes;
#[path = "hierarchy.rs"]
mod hierarchy;
#[path = "inspector_gestures.rs"]
mod inspector_gestures;
#[path = "inspector_scripts.rs"]
mod inspector_scripts;
#[path = "instance_components.rs"]
mod instance_components;
pub(crate) mod instance_script_fields;
mod instance_script_overrides;
pub(crate) mod instance_script_references;
#[path = "instances.rs"]
mod instances;
#[path = "presets.rs"]
mod presets;
#[path = "reference_contract_fixtures.rs"]
mod reference_contract_fixtures;
#[path = "reference_graph_core.rs"]
mod reference_graph_core;
#[path = "reference_graph_fixtures.rs"]
mod reference_graph_fixtures;
#[path = "reference_instances.rs"]
mod reference_instances;
#[path = "revised.rs"]
mod revised;
#[path = "script_contracts.rs"]
mod script_contracts;
mod script_enum_fields;
#[path = "script_fields.rs"]
mod script_fields;
#[path = "script_former_names.rs"]
mod script_former_names;
#[path = "section_enable.rs"]
mod section_enable;
#[path = "selection.rs"]
mod selection;
#[path = "selection_transform.rs"]
mod selection_transform;
#[path = "serialization.rs"]
mod serialization;
#[path = "settings.rs"]
mod settings;
#[path = "snapshot_handle.rs"]
mod snapshot_handle;
#[path = "transforms.rs"]
mod transforms;

use arrays::typed_array_state;
use presets::{assert_world_loads_into_node_world, dimension_preset_state};
use reference_contract_fixtures::*;
use reference_graph_core::graph_reference_node_asset_file;
use reference_graph_fixtures::*;

fn attach_world_document(state: &mut EditorState) {
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: 1,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
}

fn audio_listener_manifest() -> DescriptorManifest {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "volume",
        "Volume",
        FieldType::F32
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "spatial",
        "Spatial",
        FieldType::Bool
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "mode",
        "Mode",
        FieldType::Enum {
            variants: vec!["TwoD".to_string(), "ThreeD".to_string()],
            values: Vec::new(),
        },
    ));
    let mut hidden =
        acacia_api_desc::field_descriptor!("internalGain", "Internal Gain", FieldType::F32);
    hidden.visibility.editor_visible = false;
    descriptor.fields.push(hidden);

    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    manifest
}

fn audio_listener_node(id: &str) -> Node {
    let mut node = Node::new(id, "Audio Core");
    let mut listener = acacia_binary::Table::new();
    listener.insert("volume".to_string(), acacia_binary::Value::Float(1.0));
    node.components.insert(
        "AudioListener".to_string(),
        acacia_binary::Value::Table(listener),
    );
    node
}

/// A descriptor exercising every editor-kind branch: a bool, an enum, a
/// scalar (F32), a vector (Vec3), and an inline-uneditable Array. The enum
/// field's `display_name` deliberately differs from its `name` so tests can
/// assert the routing key is the field NAME, not the label.
fn typed_component_manifest() -> DescriptorManifest {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.TypedSample").unwrap(),
        "TypedSample",
        "Typed Sample",
        ComponentCategory::Custom("test".to_string()),
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "enabled",
        "Enabled",
        FieldType::Bool
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "mode",
        "Display Mode",
        FieldType::Enum {
            variants: vec!["Linear".to_string(), "Smooth".to_string()],
            values: Vec::new(),
        },
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "gain",
        "Gain",
        FieldType::F32
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "uv",
        "UV",
        FieldType::Vec2
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "offset",
        "Offset",
        FieldType::Vec3
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "bounds",
        "Bounds",
        FieldType::Vec4
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "orientation",
        "Orientation",
        FieldType::Quat,
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "samples",
        "Samples",
        FieldType::Array {
            element: Box::new(FieldType::F32),
        },
    ));
    // An array of an editable composite element (Vec3) expands per-element.
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "waypoints",
        "Waypoints",
        FieldType::Array {
            element: Box::new(FieldType::Vec3),
        },
    ));
    // A nested array element is not inline-editable, so this stays a single
    // read-only summary row (no expansion).
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "indices",
        "Indices",
        FieldType::Array {
            element: Box::new(FieldType::Array {
                element: Box::new(FieldType::U32),
            }),
        },
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "tint",
        "Tint",
        FieldType::Color
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "texture",
        "Texture",
        FieldType::AssetRef { asset_type: None },
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "target",
        "Target",
        FieldType::EntityRef,
    ));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
        "target_camera",
        "Target Camera",
        FieldType::ComponentRef {
            component_type: acacia_api_desc::DescriptorRef::new(
                DescriptorKey::new("acacia.render3d.Camera3D").unwrap(),
            ),
        },
    ));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    manifest
}

fn typed_component_node(id: &str) -> Node {
    let mut node = Node::new(id, "Typed");
    let mut table = acacia_binary::Table::new();
    table.insert("enabled".to_string(), acacia_binary::Value::Boolean(true));
    table.insert(
        "mode".to_string(),
        acacia_binary::Value::String("Smooth".to_string()),
    );
    table.insert("gain".to_string(), acacia_binary::Value::Float(0.5));
    table.insert(
        "uv".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.25),
            acacia_binary::Value::Float(0.75),
        ]),
    );
    table.insert(
        "offset".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(2.0),
            acacia_binary::Value::Float(3.0),
        ]),
    );
    table.insert(
        "bounds".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(1.0),
            acacia_binary::Value::Float(2.0),
            acacia_binary::Value::Float(3.0),
            acacia_binary::Value::Float(4.0),
        ]),
    );
    table.insert(
        "orientation".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(0.0),
            acacia_binary::Value::Float(1.0),
        ]),
    );
    table.insert(
        "tint".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.2),
            acacia_binary::Value::Float(0.4),
            acacia_binary::Value::Float(0.6),
            acacia_binary::Value::Float(1.0),
        ]),
    );
    table.insert(
        "texture".to_string(),
        acacia_binary::Value::String("11111111-1111-1111-1111-111111111111".to_string()),
    );
    table.insert(
        "target".to_string(),
        acacia_binary::Value::String("22222222-2222-2222-2222-222222222222".to_string()),
    );
    table.insert(
        "target_camera".to_string(),
        acacia_binary::Value::String("33333333-3333-3333-3333-333333333333".to_string()),
    );
    node.components.insert(
        "TypedSample".to_string(),
        acacia_binary::Value::Table(table),
    );
    node
}

fn typed_node_asset_file(gain: f64) -> NodeFile {
    let mut comp = acacia_binary::Table::new();
    comp.insert("gain".to_string(), acacia_binary::Value::Float(gain));
    comp.insert("enabled".to_string(), acacia_binary::Value::Boolean(true));
    let mut components = acacia_binary::Table::new();
    components.insert("TypedSample".to_string(), acacia_binary::Value::Table(comp));
    NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x700),
            name: "typed_node_asset".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x701),
            name: "NodeAssetRoot".into(),
            order: 0,
            parent: None,
            dimension: Some("3d".into()),
            transform_3d: Some(TransformData3D::default()),
            transform_2d: None,
            components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    }
}

fn typed_node_asset_file_with_child(gain: f64) -> NodeFile {
    let mut file = typed_node_asset_file(gain);
    file.nodes.push(NodeData {
        id: Uuid::from_u128(0x702),
        name: "NodeAssetChild".into(),
        order: 0,
        parent: Some(Uuid::from_u128(0x701)),
        dimension: Some("3d".into()),
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    });
    file
}

/// A world with one node instance, selected, whose child the world moved to
/// (5, 6, 7) as an instance override.
pub(crate) fn instance_with_moved_child() -> EditorState {
    let path = "node_asset://typed-child";
    let instance = Uuid::from_u128(0xF02);
    let child = acacia_node::remap_descendant_id(instance, Uuid::from_u128(0x702)).to_string();
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file_with_child(100.0));
    attach_world_document(&mut state);
    state.set_nodes(vec![instance_node(&instance.to_string(), path, None)]);
    state
        .set_node_transform_field(&child, "position", "5, 6, 7")
        .unwrap();
    state.select_node(&instance.to_string());
    state
}

fn instance_node(id: &str, source_path: &str, gain_override: Option<f64>) -> Node {
    let mut node = Node::new(id, "EnemyInstance");
    node.instance = Some(source_path.to_string());
    if let Some(gain) = gain_override {
        let mut field = acacia_binary::Table::new();
        field.insert("gain".to_string(), acacia_binary::Value::Float(gain));
        let mut comps = acacia_binary::Table::new();
        comps.insert(
            "TypedSample".to_string(),
            acacia_binary::Value::Table(field),
        );
        let mut overrides = acacia_binary::Table::new();
        overrides.insert(
            "schema".to_string(),
            acacia_binary::Value::Integer(acacia_node::node_instance::OVERRIDE_SCHEMA),
        );
        overrides.insert("components".to_string(), acacia_binary::Value::Table(comps));
        node.overrides = Some(overrides);
    }
    node
}

struct CloneResolver(NodeFile);
impl NodeInstanceResolver for CloneResolver {
    fn resolve(&mut self, _source_path: &str) -> Result<NodeFile, NodeError> {
        Ok(self.0.clone())
    }
}

/// Build a node whose `PlayerController` script carries one serialized field
/// of every base type the inspector understands, so the typed-row tests can
/// assert each widget mapping from a single fixture.
fn scripted_node(id: &str) -> Node {
    let mut fields = acacia_binary::Table::new();
    fields.insert("enabled".to_string(), acacia_binary::Value::Boolean(true));
    fields.insert("lives".to_string(), acacia_binary::Value::Integer(3));
    fields.insert("speed".to_string(), acacia_binary::Value::Float(2.5));
    fields.insert(
        "title".to_string(),
        acacia_binary::Value::String("Hero".to_string()),
    );
    fields.insert(
        "scores".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::Integer(2),
        ]),
    );
    fields.insert(
        "weights".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Float(0.5),
            acacia_binary::Value::Float(1.5),
        ]),
    );
    fields.insert(
        "tags".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::String("a".to_string()),
            acacia_binary::Value::String("b".to_string()),
        ]),
    );
    fields.insert("empty".to_string(), acacia_binary::Value::Array(Vec::new()));
    fields.insert(
        "mixed".to_string(),
        acacia_binary::Value::Array(vec![
            acacia_binary::Value::Integer(1),
            acacia_binary::Value::String("two".to_string()),
        ]),
    );
    let mut nested = acacia_binary::Table::new();
    nested.insert("x".to_string(), acacia_binary::Value::Integer(1));
    nested.insert("y".to_string(), acacia_binary::Value::Integer(2));
    fields.insert("origin".to_string(), acacia_binary::Value::Table(nested));

    let mut node = Node::new(id, "Player");
    node.scripts.insert(
        "PlayerController".to_string(),
        acacia_binary::Value::Table(fields),
    );
    node.refresh_inspector_fields();
    node
}

fn scripted_state() -> (EditorState, String) {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![scripted_node(&node_id)]);
    state.select_node(&node_id);
    // Reset the nodes a second time so selection history is cleared and the
    // no-op / edit-count assertions below start from a clean slate.
    state.set_nodes(vec![scripted_node(&node_id)]);
    state.select_node(&node_id);
    (state, node_id)
}

fn script_row<'a>(snapshot: &'a EditorPanelSnapshot, name: &str) -> &'a InspectorField {
    snapshot
        .inspector_fields
        .iter()
        .find(|field| field.group == "PlayerController" && field.name == name)
        .unwrap_or_else(|| panic!("missing script row '{name}'"))
}

fn script_behavior(full_name: &str) -> ScriptBehaviorEntry {
    ScriptBehaviorEntry::managed(
        full_name.to_string(),
        full_name
            .rsplit('.')
            .next()
            .unwrap_or(full_name)
            .to_string(),
        1,
        0,
        ScriptDimension::General,
    )
    .unwrap()
}

fn behavior_with_dimension(dimension: ScriptDimension) -> ScriptBehaviorEntry {
    ScriptBehaviorEntry::managed(
        "Game.Sample".to_string(),
        "Sample".to_string(),
        1,
        0,
        dimension,
    )
    .unwrap()
}

fn world_with_script_behaviors(full_names: &[&str]) -> (EditorState, String) {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    let behaviors = full_names
        .iter()
        .map(|full_name| script_behavior(full_name))
        .collect();
    state.set_script_behavior_manifest(behaviors, None);
    (state, node_id)
}

/// A field descriptor carrying a JSON default value, for script-field tests.
fn field_with_default(
    name: &str,
    ty: FieldType,
    default: impl Into<serde_json::Value>,
) -> FieldDescriptor {
    let mut field = acacia_api_desc::field_descriptor!(name, name, ty);
    field.default_value = Some(DescriptorValue::new(default));
    field
}

/// World with one node and a single script behaviour that carries `fields`,
/// so attach-seeding and the descriptor-driven inspector can be exercised.
fn world_with_field_script(full_name: &str, fields: Vec<FieldDescriptor>) -> (EditorState, String) {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    let mut behavior = script_behavior(full_name);
    behavior.descriptor.fields = fields;
    state.set_script_behavior_manifest(vec![behavior], None);
    (state, node_id)
}

/// The script's seeded table after attach (panics if the node/script is absent).
fn attached_script_table(state: &EditorState, node_id: &str, script: &str) -> acacia_binary::Table {
    state
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .and_then(|node| node.scripts.get(script))
        .and_then(acacia_binary::Value::as_table)
        .cloned()
        .expect("attached script table")
}
