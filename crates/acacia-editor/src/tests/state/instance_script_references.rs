use super::*;

pub(crate) fn reference_instance_state() -> (EditorState, String, String, u64) {
    let (state, _, _, friendly) = graph_reference_script_state();
    instance_from_reference_state(state, friendly)
}

pub(super) fn instance_from_reference_state(
    mut state: EditorState,
    friendly: u64,
) -> (EditorState, String, String, u64) {
    let mut source = graph_reference_node_asset_file(&state.nodes[0]);
    let mut child = source.nodes[0].clone();
    child.id = Uuid::from_u128(0x703);
    child.parent = Some(source.nodes[0].id);
    child.name = "Script Member".into();
    source.nodes[0].scripts.clear();
    source.nodes[0].components.clear();
    source.nodes[0].refs = Default::default();
    source.nodes.push(child);
    let path = "node_asset://script-references";
    state.set_nodes(Vec::new());
    state.node_asset_sources.insert(path.to_string(), source);
    let root = state.instantiate_node_asset(path, None).unwrap();
    let member = acacia_node::remap_descendant_id(root.parse().unwrap(), Uuid::from_u128(0x703));
    (state, root, member.to_string(), friendly)
}

#[test]
fn instance_script_reference_picker_and_collection_mutations_support_members() {
    let (mut state, _, member, friendly) = reference_instance_state();
    let script = "Game.OwnerScript";
    let history = state.history.undo_stack.len();
    state
        .set_node_script_reference_type(&member, script, "holder.target", Some(friendly))
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history + 1);
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    let rid = node.scripts[script]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    assert_eq!(node.refs.get(rid).unwrap().type_id(), friendly);
    assert!(state.nodes[0].scripts.is_empty());
    assert!(
        state.nodes[0].overrides.as_ref().unwrap()["nodes"]
            [Uuid::from_u128(0x703).to_string().as_str()]["scripts"][script]["holder"]
            .is_table()
    );
    state.undo();
    assert!(state.nodes[0].overrides.is_none());
    state.redo();
    for op in [
        ComponentArrayOp::Insert,
        ComponentArrayOp::Move { from: 0, to: 1 },
        ComponentArrayOp::Remove(1),
    ] {
        state
            .mutate_node_script_array(&member, script, "targets", op)
            .unwrap();
    }
    let saved = state.to_node_file().unwrap();
    state.set_nodes(
        saved
            .nodes
            .into_iter()
            .map(|node| Node::from_node_data(node, 1))
            .collect(),
    );
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    assert_eq!(
        node.scripts[script]["holder"]["target"].as_integer(),
        Some(rid as i64)
    );
    assert_eq!(node.refs.get(rid).unwrap().type_id(), friendly);
    assert_eq!(node.scripts[script]["targets"].as_array().unwrap().len(), 1);
}
