use super::*;

fn knob(state: &EditorState) -> Node {
    state
        .expanded_nodes()
        .iter()
        .find(|node| node.name == "Knob")
        .expect("Knob expands from the fragment")
        .clone()
}

fn fragment_world(path: &str, source: NodeFile) -> EditorState {
    let mut state = EditorState::default();
    state.set_component_manifest(render3d_component_manifest());
    state.node_asset_sources.insert(path.into(), source);
    attach_world_document(&mut state);
    state
}

#[test]
fn instance_member_active_state_overrides_round_trip_and_revert() {
    let path = "crate.glb#node.acacia";
    let mut state = fragment_world(path, imported_fragment_node_file());
    state.set_nodes(vec![imported_fragment_instance(
        &Uuid::new_v4().to_string(),
        path,
    )]);
    let member = knob(&state).id;
    assert!(knob(&state).active);

    state.set_node_active(&member, false).unwrap();
    assert!(!knob(&state).active);
    let saved = state.to_node_file().unwrap();
    let mut reloaded = fragment_world(path, imported_fragment_node_file());
    reloaded.set_nodes(
        saved
            .nodes
            .into_iter()
            .map(|node| Node::from_node_data(node, 1))
            .collect(),
    );
    assert!(!knob(&reloaded).active);

    state.undo();
    assert!(knob(&state).active);
    assert!(state.nodes[0].overrides.is_none());
    state.redo();
    assert!(!knob(&state).active);
    state.set_node_active(&member, true).unwrap();
    assert!(knob(&state).active);
    assert!(state.nodes[0].overrides.is_none());
}

#[test]
fn instance_member_inactive_in_its_source_can_be_activated_and_reverted() {
    let path = "inactive.glb#node.acacia";
    let mut source = imported_fragment_node_file();
    source
        .nodes
        .iter_mut()
        .find(|node| &*node.name == "Knob")
        .unwrap()
        .components
        .insert(
            DISABLED_COMPONENT_KEY.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        );
    let mut state = fragment_world(path, source);
    state.set_nodes(vec![imported_fragment_instance(
        &Uuid::new_v4().to_string(),
        path,
    )]);
    let member = knob(&state).id;
    assert!(!knob(&state).active);

    state.set_node_active(&member, true).unwrap();
    assert!(knob(&state).active);
    assert!(state.nodes[0].overrides.is_some());
    state.set_node_active(&member, false).unwrap();
    assert!(!knob(&state).active);
    assert!(state.nodes[0].overrides.is_none());
}

#[test]
fn instance_root_active_state_is_an_override_on_its_source_root() {
    let path = "crate.glb#node.acacia";
    let mut state = fragment_world(path, imported_fragment_node_file());
    let root = Uuid::new_v4().to_string();
    state.set_nodes(vec![imported_fragment_instance(&root, path)]);
    let expanded_root = |state: &EditorState| {
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == root)
            .expect("the instance root expands")
            .active
    };

    state.set_node_active(&root, false).unwrap();
    assert!(!expanded_root(&state));
    assert!(state.nodes[0].overrides.is_some());
    state.set_node_active(&root, true).unwrap();
    assert!(expanded_root(&state));
    assert!(state.nodes[0].overrides.is_none());
}
