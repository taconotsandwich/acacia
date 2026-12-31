use super::*;
use crate::play::{PlayModeBackend, PlaySessionStart};
use crate::session::{EditorCommandStatus, EditorSession};
use crate::state::Node;
use crate::state::{EditorState, SerializedReferenceEditorMetadata};
use acacia_api_desc::{
    ComponentCategory, ComponentClassification, ComponentDimension, DescriptorKey, DescriptorValue, FieldType,
    ReferenceContract, ReferenceImplementer,
};
use acacia_api_manifest::DescriptorManifest;
use acacia_editor_protocol::{EditorHostErrorKind, EditorHostRequest, EditorHostResponse, EditorHostValue};
use acacia_node::NodeFile;
use acacia_script_fields::field_map::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_U8, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind,
    DynamicReferenceRole, FIELD_TAG_REFERENCE_RID, FieldBlobEntry, FieldEntry, FieldMapMetadata, FieldMapResource,
    ReferenceBinding, ReferenceContract as FieldMapReferenceContract, ReferenceContractId, ReferenceFieldRole,
    ReferenceImplementer as FieldMapReferenceImplementer, ReferenceTypeEntry, SerializedTypeOwnerKind,
    dynamic_value_to_binary, reflection::seal_field_map_metadata_layout_fingerprints,
};
use std::path::Path;

#[derive(Debug)]
struct EditorFixture {
    host: EditorHost,
    session: EditorSession,
}

impl EditorFixture {
    fn new() -> Self {
        Self::with_session(EditorSession::new())
    }

    fn with_session(session: EditorSession) -> Self {
        Self {
            host: EditorHost::new(),
            session,
        }
    }

    fn dispatch(&mut self, request: EditorHostRequest) -> EditorHostResponse {
        self.host.dispatch(&mut self.session, request)
    }

    fn dispatch_spec(
        &mut self,
        spec: &acacia_editor_protocol::routes::RouteSpec,
        request: &EditorHostRequest,
    ) -> EditorHostResponse {
        self.host.dispatch_spec(&mut self.session, spec, request)
    }

    fn dispatch_json(&mut self, request: &str) -> String {
        self.host.dispatch_json(&mut self.session, request)
    }
}

#[path = "active_tool.rs"]
mod active_tool;
#[path = "asset_bytes.rs"]
mod asset_bytes;
#[path = "asset_fields.rs"]
mod asset_fields;
#[path = "asset_import.rs"]
mod asset_import;
#[path = "asset_labels.rs"]
mod asset_labels;
#[path = "asset_move.rs"]
mod asset_move;
#[path = "descriptors.rs"]
mod descriptors;
#[path = "import_diagnostics.rs"]
mod import_diagnostics;
#[path = "inspection_values.rs"]
mod inspection_values;
mod instance_scripts;
#[path = "integer_arguments.rs"]
mod integer_arguments;
#[path = "live_transforms.rs"]
mod live_transforms;
#[path = "node_assets.rs"]
mod node_assets;
#[path = "nodes.rs"]
mod nodes;
#[path = "package_routes.rs"]
pub(crate) mod package_routes;
#[path = "package_test_support.rs"]
mod package_test_support;
#[path = "play_plans.rs"]
pub(crate) mod play_plans;
#[path = "profiler.rs"]
mod profiler;
#[path = "project_package_recovery.rs"]
mod project_package_recovery;
#[path = "project_package_transaction.rs"]
mod project_package_transaction;
#[path = "project_packages.rs"]
mod project_packages;
#[path = "property_schema.rs"]
mod property_schema;
#[path = "references.rs"]
mod references;
#[path = "routing_architecture.rs"]
mod routing_architecture;
#[path = "scripts.rs"]
mod scripts;
mod section_enable;
#[path = "settings_fields.rs"]
mod settings_fields;
#[path = "snapshots_console.rs"]
mod snapshots_console;
#[path = "transforms.rs"]
mod transforms;
#[path = "undo_asset_records.rs"]
mod undo_asset_records;
#[path = "undo_node_records.rs"]
mod undo_node_records;
#[path = "undo_operations.rs"]
mod undo_operations;
#[path = "undo_scope.rs"]
mod undo_scope;
#[path = "unset_groups.rs"]
mod unset_groups;
#[path = "world_assets_ui.rs"]
mod world_assets_ui;

#[derive(Debug)]
struct LogPlayBackend {
    step_logs: Vec<PlayLog>,
    active: bool,
    stepped_frames: u32,
}

impl LogPlayBackend {
    fn new(step_logs: Vec<PlayLog>) -> Self {
        Self {
            step_logs,
            active: false,
            stepped_frames: 0,
        }
    }
}

impl PlayModeBackend for LogPlayBackend {
    fn set_viewport(&mut self, _viewport: crate::play::PlayViewport) -> Result<(), crate::play::PlayError> {
        Ok(())
    }

    fn enter(&mut self, _start: PlaySessionStart<'_>) -> Result<PlayStepResult, crate::play::PlayError> {
        self.active = true;
        Ok(PlayStepResult::default())
    }

    fn step(&mut self, frames: u32) -> Result<PlayStepResult, crate::play::PlayError> {
        self.stepped_frames += frames;
        Ok(PlayStepResult {
            frame: self.stepped_frames as u64,
            logs: self.step_logs.clone(),
            ..PlayStepResult::default()
        })
    }

    fn exit(&mut self) -> Result<(), crate::play::PlayError> {
        self.active = false;
        Ok(())
    }

    fn snapshot(&self) -> Result<NodeFile, crate::play::PlayError> {
        Err(crate::play::PlayError::NotActive)
    }

    fn new_instance(&self) -> Option<Box<dyn PlayModeBackend + Send>> {
        Some(Box::new(Self::new(self.step_logs.clone())))
    }

    fn is_active(&self) -> bool {
        self.active
    }

    fn scripts_loaded(&self) -> bool {
        false
    }
}

fn test_node_file(nodes: Vec<acacia_node::NodeData>) -> acacia_node::NodeFile {
    acacia_node::NodeFile {
        header: acacia_node::NodeHeader {
            id: uuid::Uuid::from_u128(0xfeed),
            name: "TestWorld".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: acacia_node::NodeSettings::default(),
        },
        nodes,
    }
}

fn test_node_2d(id: uuid::Uuid, name: &str, position: [f32; 2]) -> acacia_node::NodeData {
    acacia_node::NodeData {
        id,
        name: name.into(),
        order: 0,
        parent: None,
        dimension: Some("2d".into()),
        transform_3d: None,
        transform_2d: Some(acacia_node::TransformData2D {
            position,
            rotation: 0.0,
            scale: [1.0, 1.0],
        }),
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn test_node_3d(id: uuid::Uuid, name: &str, position: [f32; 3]) -> acacia_node::NodeData {
    acacia_node::NodeData {
        id,
        name: name.into(),
        order: 0,
        parent: None,
        dimension: Some("3d".into()),
        transform_3d: Some(acacia_node::TransformData3D {
            position,
            rotation: [0.0, 0.0, 0.0, 1.0],
            scale: [1.0, 1.0, 1.0],
        }),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    }
}

fn audio_listener_host() -> (EditorFixture, String) {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("volume", "Volume", FieldType::F32));
    descriptor.fields.push(acacia_api_desc::field_descriptor!(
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
    let mut emitter = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.audio.AudioEmitter").unwrap(),
        "AudioEmitter",
        "Audio Emitter",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    let mut gain = acacia_api_desc::field_descriptor!("gain", "Gain", FieldType::F32);
    gain.default_value = Some(DescriptorValue::new(0.75));
    emitter.fields.push(gain);
    manifest.components.push(emitter);

    let node_id = uuid::Uuid::new_v4().to_string();
    let mut node = Node::new(node_id.clone(), "Audio Core");
    let mut listener = acacia_binary::Table::new();
    listener.insert("volume".to_string(), acacia_binary::Value::Float(1.0));
    listener.insert(
        "targetEmitter".to_string(),
        acacia_binary::Value::String(node_id.clone()),
    );
    node.components
        .insert("AudioListener".to_string(), acacia_binary::Value::Table(listener));

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state.set_nodes(vec![node]);
    (EditorFixture::with_session(EditorSession::from_state(state)), node_id)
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

/// Create a top-level node of an explicit kind and return its id. Clears the
/// default selection first so the create lands at top level rather than
/// inheriting the 3D root's kind.
fn create_top_level_node(host: &mut EditorFixture, dimension: &str) -> String {
    host.session.select_nodes(&[]);
    let response = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.WorldNodes.CreateNode")
            .with_argument("options", object([("dimension", dimension.into())])),
    );
    assert!(response.is_success(), "create {dimension} node: {response:?}");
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
fn transform_3d_argument(position: [f64; 3], rotation: [f64; 4], scale: [f64; 3]) -> EditorHostValue {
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

// GetTransform2D on a 2D node returns the native planar shape: vec2
// position, scalar rotation, and vec2 scale.

/// Build a host whose project carries a saved node asset, returning the host,
/// the asset's project-relative path, and the tempdir guard (which the caller
/// must keep alive so the asset resolves off disk). Used by the instantiate
/// determinism tests below.
fn host_with_saved_node_asset() -> (EditorFixture, String, tempfile::TempDir) {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    // A child node to capture as a reusable node asset.
    let (_, child_id) = session.create_node_with_options(
        Some("Reusable"),
        crate::state::NewNodeParent::TopLevel,
        None,
        NodeDimension::D3,
    );
    let child_id = child_id.expect("child node created");
    let mut host = EditorFixture::with_session(session);
    let saved = host.dispatch(
        EditorHostRequest::new("Acacia.Editor.Session.NodeAssets.CreateNodeAsset")
            .with_argument("node", child_id.into())
            .with_argument("name", "Reusable".into()),
    );
    assert!(saved.is_success(), "save node asset: {saved:?}");
    let asset_path = saved.value.unwrap().as_str().unwrap().to_string();
    (host, asset_path, temp)
}

fn host_reference_dynamic_field(
    name: &str,
    kind: DynamicFieldKind,
    element_tag: u8,
    element_layout: Vec<AggregateLeaf>,
) -> DynamicFieldEntry {
    DynamicFieldEntry {
        former_names: Vec::new(),
        replication: Default::default(),
        kind,
        element_tag,
        key_tag: 0,
        value_tag: 0,
        name: name.to_string(),
        element_layout,
        key_layout: Vec::new(),
        value_layout: Vec::new(),
    }
}

fn host_reference_metadata(implementer_name: &str, implementer_id: u64) -> SerializedReferenceEditorMetadata {
    let targets = host_reference_dynamic_field("targets", DynamicFieldKind::Array, FIELD_TAG_REFERENCE_RID, Vec::new());
    let aggregate_targets = host_reference_dynamic_field(
        "aggregate_targets",
        DynamicFieldKind::Array,
        DYNAMIC_TAG_AGGREGATE,
        vec![
            AggregateLeaf {
                path: "Holder.Target".to_string(),
                tag: FIELD_TAG_REFERENCE_RID,
                former_names: Vec::new(),
            },
            AggregateLeaf {
                path: "Weight".to_string(),
                tag: 1,
                former_names: Vec::new(),
            },
        ],
    );
    let empty = acacia_binary::Value::Array(Vec::new());
    let owner_name = "Game.Owner";
    let owner_type_id = xxhash_rust::xxh64::xxh64(owner_name.as_bytes(), 0);
    let label = host_reference_dynamic_field("Label", DynamicFieldKind::Array, DYNAMIC_TAG_U8, Vec::new());
    let label_default =
        acacia_binary::Value::Array(vec![acacia_binary::Value::Integer(7), acacia_binary::Value::Integer(8)]);
    let resource = FieldMapResource::from_metadata(
        seal_field_map_metadata_layout_fingerprints(FieldMapMetadata {
            script_types: vec![FieldBlobEntry {
                network_schema_id: 0,
                type_id: owner_type_id,
                layout_fingerprint: 0,
                blob_size: 8,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    former_names: Vec::new(),
                    replication: Default::default(),
                    type_tag: FIELD_TAG_REFERENCE_RID,
                    ecs_offset: 0,
                    name: "target".to_string(),
                }],
                dynamic_fields: vec![targets.clone(), aggregate_targets.clone()],
                default_blob: vec![0; 8],
                dynamic_defaults: vec![
                    DynamicFieldDefault {
                        name: targets.name.clone(),
                        bytes: dynamic_value_to_binary(&empty, &targets).unwrap(),
                    },
                    DynamicFieldDefault {
                        name: aggregate_targets.name.clone(),
                        bytes: dynamic_value_to_binary(&empty, &aggregate_targets).unwrap(),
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
                    blob_size: 3,
                    blob_alignment: 1,
                    fields: ["A", "B", "C"]
                        .into_iter()
                        .enumerate()
                        .map(|(offset, name)| FieldEntry {
                            former_names: Vec::new(),
                            replication: Default::default(),
                            type_tag: DYNAMIC_TAG_U8,
                            ecs_offset: offset as u16,
                            name: name.to_string(),
                        })
                        .collect(),
                    dynamic_fields: vec![label.clone()],
                    default_blob: vec![4, 5, 6],
                    dynamic_defaults: vec![DynamicFieldDefault {
                        name: label.name.clone(),
                        bytes: dynamic_value_to_binary(&label_default, &label).unwrap(),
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

fn audio_listener_manifest() -> DescriptorManifest {
    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.audio.AudioListener").unwrap(),
        "AudioListener",
        "Audio Listener",
        ComponentCategory::Audio,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor
        .fields
        .push(acacia_api_desc::field_descriptor!("volume", "Volume", FieldType::F32));
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);
    manifest
}

// The shell installs the built-in manifest once, but opening a project replaces
// the session wholesale. This proves the host re-applies the retained
// manifest to the freshly opened session: a node carrying `AudioListener`
// must render as the typed "Audio Listener / Volume" group rather than
// degrading to raw rows.

fn script_attach_host() -> (EditorFixture, String) {
    let node_id = uuid::Uuid::new_v4().to_string();
    let node = Node::new(node_id.clone(), "Player");
    let mut state = EditorState::default();
    state.set_nodes(vec![node]);
    state.set_script_behavior_manifest(
        vec![
            crate::state::ScriptBehaviorEntry::managed(
                "Game.SampleBehaviour".to_string(),
                "SampleBehaviour".to_string(),
                1,
                0,
                crate::state::NodeDimension::General,
            )
            .unwrap(),
        ],
        None,
    );
    (EditorFixture::with_session(EditorSession::from_state(state)), node_id)
}
