//! A component attached to a node instance's root or member is an override
//! on the instance: the source keeps its nodes as they are, and the world
//! file records the addition.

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

fn holds_marker(state: &EditorState, id: &str) -> bool {
    state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == id)
        .expect("expanded node")
        .components
        .contains_key("Marker")
}

#[test]
fn a_component_attached_to_an_instance_node_is_an_override_that_reloads() {
    let instance = Uuid::from_u128(0xF05);
    let child_source = Uuid::from_u128(0x702).to_string();
    let child = acacia_node::remap_descendant_id(instance, Uuid::from_u128(0x702)).to_string();
    for (node, member) in [(instance.to_string(), None), (child, Some(&child_source))] {
        let mut state = instance_world(vec![instance_node(&instance.to_string(), SOURCE, None)]);

        state.attach_component_to_node(&node, "Marker").unwrap();

        assert!(holds_marker(&state, &node), "{node}");
        let overrides = state.nodes[0]
            .overrides
            .as_ref()
            .expect("instance overrides");
        let components = match member {
            None => &overrides["components"],
            Some(member) => &overrides["nodes"][member.as_str()]["components"],
        };
        assert!(components["Marker"].is_table(), "{overrides:?}");
        assert!(!state.nodes[0].components.contains_key("Marker"));

        let saved = state.to_node_file().unwrap();
        let reloaded = instance_world(
            saved
                .nodes
                .into_iter()
                .map(|node| Node::from_node_data(node, 1))
                .collect(),
        );
        assert!(holds_marker(&reloaded, &node), "{node} reloaded");

        state.undo();
        assert!(!holds_marker(&state, &node));
        assert!(state.nodes[0].overrides.is_none());
    }
}
