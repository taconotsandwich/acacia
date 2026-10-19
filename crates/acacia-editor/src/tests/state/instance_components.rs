//! A component or script attached to a node instance's root or member is an
//! override on the instance: the source keeps its nodes as they are, and the
//! world file records the addition.

use super::*;

const SOURCE: &str = "node_asset://typed-child";

/// The typed node asset's manifest, with a Marker component its nodes lack.
fn marker_manifest() -> DescriptorManifest {
    let mut manifest = typed_component_manifest();
    manifest
        .components
        .push(acacia_api_desc::component_descriptor!(
            DescriptorKey::new("acacia.test.Marker").unwrap(),
            "Marker",
            "Marker",
            ComponentCategory::Custom("test".to_string()),
            ComponentClassification::authoring(),
            ComponentDimension::Any,
        ));
    manifest
}

/// A world holding `nodes`, which instance the typed node asset with a child.
fn instance_world(nodes: Vec<Node>) -> EditorState {
    let mut state = EditorState::default();
    state.set_component_manifest(marker_manifest());
    state
        .node_asset_sources
        .insert(SOURCE.to_string(), typed_node_asset_file_with_child(100.0));
    attach_world_document(&mut state);
    state.set_nodes(nodes);
    state
}

fn expanded<'a>(state: &'a EditorState, id: &str) -> &'a Node {
    state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == id)
        .expect("expanded node")
}

fn holds_marker(state: &EditorState, id: &str) -> bool {
    expanded(state, id).components.contains_key("Marker")
}

fn holds_mover(state: &EditorState, id: &str) -> bool {
    expanded(state, id).scripts.contains_key("Game.Mover")
}

/// The instance's root and its child, each with where the child's overrides
/// live in the instance (the root's are the instance's own).
fn instance_nodes() -> [(String, Option<String>); 2] {
    let instance = Uuid::from_u128(0xF05);
    let child_source = Uuid::from_u128(0x702).to_string();
    let child = acacia_node::remap_descendant_id(instance, Uuid::from_u128(0x702)).to_string();
    [(instance.to_string(), None), (child, Some(child_source))]
}

fn reloaded(state: &EditorState) -> EditorState {
    let saved = state.to_node_file().unwrap();
    let mut reloaded = instance_world(
        saved
            .nodes
            .into_iter()
            .map(|node| Node::from_node_data(node, 1))
            .collect(),
    );
    reloaded.set_script_behavior_manifest(vec![script_behavior("Game.Mover")], None);
    reloaded
}

#[test]
fn a_component_attached_to_an_instance_node_is_an_override_that_reloads() {
    for (node, member) in instance_nodes() {
        let instance = Uuid::from_u128(0xF05).to_string();
        let mut state = instance_world(vec![instance_node(&instance, SOURCE, None)]);

        state.attach_component_to_node(&node, "Marker").unwrap();

        assert!(holds_marker(&state, &node), "{node}");
        let overrides = state.nodes[0]
            .overrides
            .as_ref()
            .expect("instance overrides");
        let components = match &member {
            None => &overrides["components"],
            Some(member) => &overrides["nodes"][member.as_str()]["components"],
        };
        assert!(components["Marker"].is_table(), "{overrides:?}");
        assert!(!state.nodes[0].components.contains_key("Marker"));
        assert!(holds_marker(&reloaded(&state), &node), "{node} reloaded");

        state.undo();
        assert!(!holds_marker(&state, &node));
        assert!(state.nodes[0].overrides.is_none());
    }
}

/// Unity adds a script on a prefab instance's root or child as an override
/// of the instance, as it does a component.
#[test]
fn a_script_attached_to_an_instance_node_is_an_override_that_reloads() {
    for (node, member) in instance_nodes() {
        let instance = Uuid::from_u128(0xF05).to_string();
        let mut state = instance_world(vec![instance_node(&instance, SOURCE, None)]);
        state.set_script_behavior_manifest(vec![script_behavior("Game.Mover")], None);

        state.attach_script_to_node(&node, "Game.Mover").unwrap();

        assert!(holds_mover(&state, &node), "{node}");
        let overrides = state.nodes[0]
            .overrides
            .as_ref()
            .expect("instance overrides");
        let scripts = match &member {
            None => &overrides["scripts"],
            Some(member) => &overrides["nodes"][member.as_str()]["scripts"],
        };
        assert!(scripts["Game.Mover"].is_table(), "{overrides:?}");
        assert!(state.nodes[0].scripts.is_empty());
        assert!(holds_mover(&reloaded(&state), &node), "{node} reloaded");

        state.attach_script_to_node(&node, "Game.Mover").unwrap();
        state.undo();
        assert!(!holds_mover(&state, &node));
        assert!(state.nodes[0].overrides.is_none());
    }
}
