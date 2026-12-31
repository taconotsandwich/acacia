//! What a snapshot says of the components a node instance's members have in
//! their source, which decides whether a property reads as overridden.

use super::*;
use crate::state::EditorPanelSnapshot;

const SOURCE: &str = "node_asset://typed-child";

/// A plain node and an instance of `source` that sets its own gain.
fn world(source: NodeFile) -> EditorState {
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    attach_world_document(&mut state);
    expand(&mut state, source);
    state
}

/// Expand the world of [`world`] again, its source being `source` now.
fn expand(state: &mut EditorState, source: NodeFile) {
    state.node_asset_sources.insert(SOURCE.to_string(), source);
    state.set_nodes(vec![
        Node::new(plain(), "Plain"),
        instance_node(&instance(), SOURCE, Some(5.0)),
    ]);
}

fn plain() -> String {
    Uuid::from_u128(0xF10).to_string()
}

fn instance() -> String {
    Uuid::from_u128(0xF11).to_string()
}

fn child() -> String {
    acacia_node::remap_descendant_id(Uuid::from_u128(0xF11), Uuid::from_u128(0x702)).to_string()
}

fn source_gain(snapshot: &EditorPanelSnapshot) -> f64 {
    snapshot.instance_baselines.get(&instance()).unwrap()["TypedSample"]["gain"]
        .as_float()
        .unwrap()
}

#[test]
fn a_member_has_the_components_of_its_source_and_a_plain_node_has_none() {
    let snapshot = world(typed_node_asset_file_with_child(100.0)).snapshot();

    assert_eq!(source_gain(&snapshot), 100.0, "the instance's own gain is 5");
    assert!(snapshot.instance_baselines.get(&child()).unwrap().is_empty());
    assert!(snapshot.instance_baselines.get(&plain()).is_none());
}

#[test]
fn a_changed_source_shows_in_the_next_snapshot_and_not_in_an_earlier_one() {
    let mut state = world(typed_node_asset_file_with_child(100.0));
    let earlier = state.snapshot();
    assert_eq!(earlier.instance_baselines, state.snapshot().instance_baselines);

    expand(&mut state, typed_node_asset_file_with_child(20.0));
    let next = state.snapshot();

    assert_eq!((source_gain(&earlier), source_gain(&next)), (100.0, 20.0));
    assert_ne!(earlier.instance_baselines, next.instance_baselines);
}

#[test]
fn a_member_more_or_less_is_a_difference() {
    let mut state = world(typed_node_asset_file(100.0));
    let without = state.snapshot();
    expand(&mut state, typed_node_asset_file_with_child(100.0));
    let with = state.snapshot();

    assert_ne!(without.instance_baselines, with.instance_baselines);
    assert_ne!(with.instance_baselines, without.instance_baselines);
}

#[test]
fn a_source_that_only_moved_has_the_same_components() {
    let mut state = world(typed_node_asset_file_with_child(100.0));
    let earlier = state.snapshot();
    let mut moved = typed_node_asset_file_with_child(100.0);
    moved.nodes[1].transform_3d.as_mut().unwrap().position = [1.0, 2.0, 3.0];
    expand(&mut state, moved);

    assert_eq!(earlier.instance_baselines, state.snapshot().instance_baselines);
}

#[test]
fn a_closed_world_has_no_members() {
    let open = || world(typed_node_asset_file_with_child(100.0));
    let mut closed = open();
    closed.close_world_document();
    let mut replaced = open();
    replaced.set_project("Other", "/tmp/other", "Loaded");

    for state in [closed, replaced] {
        assert!(state.snapshot().instance_baselines.get(&instance()).is_none());
    }
}

#[test]
fn snapshots_of_an_unchanged_world_share_the_components() {
    let state = world(typed_node_asset_file_with_child(100.0));
    let (first, second) = (state.snapshot(), state.snapshot());
    let components = |snapshot: &EditorPanelSnapshot| -> *const acacia_binary::Table {
        snapshot.instance_baselines.get(&instance()).unwrap()
    };

    assert!(std::ptr::eq(components(&first), components(&second)));
}

#[test]
fn f32_override_and_inspect_match_widened_prefab_baseline_while_f64_stays_exact() {
    use acacia_editor_protocol::{EditorHostRequest, EditorHostValue};

    let mut descriptor = acacia_api_desc::component_descriptor!(
        DescriptorKey::new("acacia.test.FloatCompare").unwrap(),
        "FloatCompare",
        "Float Compare",
        ComponentCategory::Core,
        ComponentClassification::authoring(),
        ComponentDimension::Any,
    );
    descriptor.fields = vec![
        acacia_api_desc::field_descriptor!("gain", "Gain", FieldType::F32),
        acacia_api_desc::field_descriptor!("precise", "Precise", FieldType::F64),
    ];
    let mut manifest = DescriptorManifest::new();
    manifest.components.push(descriptor);

    let widened_point_one = f64::from(0.1_f32);
    let widened_point_three = f64::from(0.3_f32);
    let mut source_comp = acacia_binary::Table::new();
    source_comp.insert("gain".to_string(), acacia_binary::Value::Float(widened_point_one));
    source_comp.insert("precise".to_string(), acacia_binary::Value::Float(widened_point_three));
    let mut source_components = acacia_binary::Table::new();
    source_components.insert("FloatCompare".to_string(), acacia_binary::Value::Table(source_comp));
    let source = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0x900),
            name: "float_prefab".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![NodeData {
            id: Uuid::from_u128(0x901),
            name: "PrefabRoot".into(),
            order: 0,
            parent: None,
            dimension: Some("general".into()),
            transform_3d: None,
            transform_2d: None,
            components: source_components,
            scripts: acacia_binary::Table::new(),
            refs: Default::default(),
            instance: None,
            overrides: None,
        }],
    };

    let inst_id = Uuid::from_u128(0x902).to_string();
    let mut inst = Node::new_with_dimension(&inst_id, "Instance", NodeDimension::General);
    inst.instance = Some("node_asset://float-prefab".to_string());

    let mut state = EditorState::default();
    state.set_component_manifest(manifest);
    state
        .node_asset_sources
        .insert("node_asset://float-prefab".to_string(), source);
    attach_world_document(&mut state);
    state.set_nodes(vec![inst]);
    state
        .set_node_component_field(&inst_id, "FloatCompare", "gain", "0.1")
        .unwrap();
    assert!(
        state.nodes[0].overrides.is_none(),
        "writing 0.1 to an F32 field whose prefab baseline is f64::from(0.1_f32) must auto-revert: {:?}",
        state.nodes[0].overrides
    );

    state
        .set_node_component_field(&inst_id, "FloatCompare", "precise", "0.3")
        .unwrap();
    assert!(state.nodes[0].overrides.is_some());
    state
        .set_node_component_field(&inst_id, "FloatCompare", "precise", &widened_point_three.to_string())
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());

    let plain_id = Uuid::from_u128(0x904).to_string();
    let mut plain = Node::new_with_dimension(&plain_id, "Plain", NodeDimension::General);
    plain.components.insert(
        "FloatCompare".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.set_nodes(vec![(*state.nodes[0]).clone(), plain]);
    state
        .set_node_component_field(&plain_id, "FloatCompare", "gain", "0.3")
        .unwrap();
    state
        .set_node_component_field(&plain_id, "FloatCompare", "precise", &widened_point_three.to_string())
        .unwrap();
    let saved_toml = acacia_node::save::to_toml_string(&state.to_node_file().unwrap()).unwrap();
    assert!(saved_toml.contains("gain = 0.3\n"), "{saved_toml}");
    assert!(
        saved_toml.contains(&format!("precise = {widened_point_three}\n")),
        "{saved_toml}"
    );

    let mut session = crate::session::EditorSession::from_state(state);
    let inspect = crate::host::EditorHost::new().dispatch(
        &mut session,
        EditorHostRequest::new("Acacia.Editor.Session.Inspector.Inspect").with_argument("node", inst_id.into()),
    );
    assert!(inspect.is_success(), "{inspect:?}");
    let Some(EditorHostValue::Object(ctx)) = inspect.value else {
        panic!("expected context");
    };
    let Some(EditorHostValue::List(comps)) = ctx.get("components") else {
        panic!("expected components");
    };
    let Some(EditorHostValue::Object(comp)) = comps.first() else {
        panic!("expected FloatCompare");
    };
    let Some(EditorHostValue::List(props)) = comp.get("properties") else {
        panic!("expected properties");
    };
    for entry in props {
        let EditorHostValue::Object(prop) = entry else {
            panic!("expected property object");
        };
        assert_eq!(
            prop.get("isOverridden"),
            Some(&EditorHostValue::Bool(false)),
            "{prop:?}"
        );
    }
}
