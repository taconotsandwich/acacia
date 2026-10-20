use super::*;

const SOURCE: &str = "node_asset://script-fields";
const SCRIPT: &str = "Game.Mover";

fn instance_state() -> (EditorState, String, String) {
    let mut source = typed_node_asset_file_with_child(100.0);
    for node in &mut source.nodes {
        node.scripts.insert(
            SCRIPT.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([
                ("speed".to_string(), acacia_binary::Value::Float(3.5)),
                ("loops".to_string(), acacia_binary::Value::Integer(2)),
            ])),
        );
    }
    let root = Uuid::from_u128(0xF06);
    let member = acacia_node::remap_descendant_id(root, Uuid::from_u128(0x702));
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(typed_component_manifest());
    let mut behavior = script_behavior(SCRIPT);
    behavior.descriptor.fields = vec![
        field_with_default("speed", FieldType::F32, 3.5),
        field_with_default("loops", FieldType::I32, 2),
    ];
    state.set_script_behavior_manifest(vec![behavior], None);
    state.node_asset_sources.insert(SOURCE.to_string(), source);
    state.set_nodes(vec![instance_node(&root.to_string(), SOURCE, None)]);
    (state, root.to_string(), member.to_string())
}

fn expanded<'a>(state: &'a EditorState, id: &str) -> &'a Node {
    state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == id)
        .unwrap()
}

fn script_override<'a>(state: &'a EditorState, id: &str) -> &'a acacia_binary::Value {
    let overrides = state.nodes[0].overrides.as_ref().unwrap();
    if id == state.nodes[0].id {
        &overrides["scripts"][SCRIPT]
    } else {
        &overrides["nodes"][Uuid::from_u128(0x702).to_string().as_str()]["scripts"][SCRIPT]
    }
}

fn reload(state: &EditorState) -> EditorState {
    let saved = state.to_node_file().unwrap();
    let text = acacia_node::to_toml_string(&saved).unwrap();
    let saved: NodeFile = toml::from_str(&text).unwrap();
    let (mut loaded, _, _) = instance_state();
    loaded.set_nodes(
        saved
            .nodes
            .into_iter()
            .map(|node| Node::from_node_data(node, 1))
            .collect(),
    );
    loaded
}

#[test]
fn instance_script_field_edit_is_one_root_override_with_undo_redo_and_reload() {
    let (_, root, member) = instance_state();
    for id in [member, root] {
        let (mut state, _, _) = instance_state();
        state.select_node(&id);
        let history = state.history.undo_stack.len();
        state
            .set_selected_node_script_field(SCRIPT, "speed", "7")
            .unwrap();
        assert_eq!(state.history.undo_stack.len(), history + 1);
        assert_eq!(state.nodes.len(), 1);
        assert!(state.nodes[0].scripts.is_empty());
        assert_eq!(script_override(&state, &id)["speed"].as_float(), Some(7.0));
        assert_eq!(
            expanded(&state, &id).scripts[SCRIPT]["speed"].as_float(),
            Some(7.0)
        );
        assert_eq!(
            expanded(&reload(&state), &id).scripts[SCRIPT]["speed"].as_float(),
            Some(7.0)
        );
        state.undo();
        assert!(state.nodes[0].overrides.is_none());
        assert_eq!(
            expanded(&state, &id).scripts[SCRIPT]["speed"].as_float(),
            Some(3.5)
        );
        state.redo();
        assert_eq!(
            expanded(&state, &id).scripts[SCRIPT]["speed"].as_float(),
            Some(7.0)
        );
        let history = state.history.undo_stack.len();
        state
            .set_node_script_field(&id, SCRIPT, "speed", "7")
            .unwrap();
        assert_eq!(state.history.undo_stack.len(), history);
        state
            .set_node_script_field(&id, SCRIPT, "speed", "3.5")
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
    }
}

#[test]
fn instance_script_field_auto_revert_keeps_other_edits_and_instances() {
    let (mut state, root, member) = instance_state();
    state
        .set_node_script_field(&root, SCRIPT, "loops", "4")
        .unwrap();
    state
        .set_node_script_field(&member, SCRIPT, "speed", "8")
        .unwrap();
    state
        .set_node_script_field(&member, SCRIPT, "loops", "9")
        .unwrap();
    state
        .set_node_script_field(&member, SCRIPT, "speed", "3.5")
        .unwrap();
    assert_eq!(
        expanded(&state, &member).scripts[SCRIPT]["loops"].as_integer(),
        Some(9)
    );
    state
        .set_node_script_field(&member, SCRIPT, "loops", "2")
        .unwrap();
    assert!(!state.nodes[0]
        .overrides
        .as_ref()
        .unwrap()
        .contains_key("nodes"));
    assert_eq!(
        script_override(&state, &root)["loops"].as_integer(),
        Some(4)
    );
    assert_eq!(
        state.node_asset_sources[SOURCE].nodes[1].scripts[SCRIPT]["speed"].as_float(),
        Some(3.5)
    );
}
