use super::*;

const SOURCE: &str = "node_asset://script-fields";
const SCRIPT: &str = "Game.Mover";

pub(crate) fn instance_state() -> (EditorState, String, String) {
    instance_state_for_script(SCRIPT, "script://GameAssembly/Game.Mover")
}

pub(crate) fn instance_state_for_script(
    script: &str,
    descriptor_key: &str,
) -> (EditorState, String, String) {
    let mut source = typed_node_asset_file_with_child(100.0);
    for node in &mut source.nodes {
        node.scripts.insert(
            script.to_string(),
            acacia_binary::Value::Table(acacia_binary::Table::from_iter([
                ("speed".to_string(), acacia_binary::Value::Float(3.5)),
                ("loops".to_string(), acacia_binary::Value::Integer(2)),
                (
                    "mode".to_string(),
                    acacia_binary::Value::String("Idle".to_string()),
                ),
                ("mask".to_string(), acacia_binary::Value::Integer(1)),
                (
                    "target".to_string(),
                    acacia_binary::Value::String(String::new()),
                ),
                (
                    "settings".to_string(),
                    acacia_binary::Value::Table(acacia_binary::Table::from_iter([
                        ("gain".to_string(), acacia_binary::Value::Float(2.0)),
                        ("enabled".to_string(), acacia_binary::Value::Boolean(true)),
                    ])),
                ),
                (
                    "scores".to_string(),
                    acacia_binary::Value::Array(vec![
                        acacia_binary::Value::Integer(1),
                        acacia_binary::Value::Integer(2),
                        acacia_binary::Value::Integer(3),
                    ]),
                ),
            ])),
        );
    }
    let root = Uuid::from_u128(0xF06);
    let member = acacia_node::remap_descendant_id(root, Uuid::from_u128(0x702));
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_component_manifest(typed_component_manifest());
    let mut behavior = script_behavior(script);
    behavior.descriptor.key = acacia_api_desc::DescriptorKey::new(descriptor_key).unwrap();
    behavior.descriptor.fields = vec![
        field_with_default("speed", FieldType::F32, 3.5),
        field_with_default("loops", FieldType::I32, 2),
        field_with_default(
            "mode",
            FieldType::Enum {
                variants: vec!["Idle".to_string(), "Run".to_string()],
            },
            "Idle",
        ),
        field_with_default("mask", FieldType::U32, 1),
        field_with_default("target", FieldType::EntityRef, ""),
        field_with_default(
            "settings",
            FieldType::Table {
                fields: vec![
                    field_with_default("gain", FieldType::F32, 2.0),
                    field_with_default("enabled", FieldType::Bool, true),
                ],
            },
            serde_json::json!({"gain": 2.0, "enabled": true}),
        ),
        field_with_default(
            "scores",
            FieldType::Array {
                element: Box::new(FieldType::I32),
            },
            serde_json::json!([1, 2, 3]),
        ),
    ];
    behavior
        .descriptor
        .fields
        .iter_mut()
        .find(|field| field.name == "mask")
        .unwrap()
        .attributes
        .push(acacia_api_desc::FieldAttribute::marker("Flags"));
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
    assert!(
        !state.nodes[0]
            .overrides
            .as_ref()
            .unwrap()
            .contains_key("nodes")
    );
    assert_eq!(
        script_override(&state, &root)["loops"].as_integer(),
        Some(4)
    );
    assert_eq!(
        state.node_asset_sources[SOURCE].nodes[1].scripts[SCRIPT]["speed"].as_float(),
        Some(3.5)
    );
}

fn scores(state: &EditorState, id: &str) -> Vec<i64> {
    expanded(state, id).scripts[SCRIPT]["scores"]
        .as_array()
        .unwrap()
        .iter()
        .map(|value| value.as_integer().unwrap())
        .collect()
}

#[test]
fn instance_script_array_edits_override_the_root_and_round_trip() {
    let (_, root, member) = instance_state();
    for id in [member, root] {
        let (mut state, _, _) = instance_state();
        let history = state.history.undo_stack.len();
        state
            .mutate_node_script_array(&id, SCRIPT, "scores", ComponentArrayOp::Insert)
            .unwrap();
        assert_eq!(state.history.undo_stack.len(), history + 1);
        assert_eq!(scores(&state, &id), [1, 2, 3, 0]);
        assert_eq!(
            script_override(&state, &id)["scores"]
                .as_array()
                .unwrap()
                .len(),
            4
        );
        assert!(state.nodes[0].scripts.is_empty());
        assert_eq!(scores(&reload(&state), &id), [1, 2, 3, 0]);
        state.undo();
        assert_eq!(scores(&state, &id), [1, 2, 3]);
        assert!(state.nodes[0].overrides.is_none());
        state.redo();
        assert_eq!(scores(&state, &id), [1, 2, 3, 0]);
        state
            .mutate_node_script_array(
                &id,
                SCRIPT,
                "scores",
                ComponentArrayOp::Move { from: 3, to: 0 },
            )
            .unwrap();
        assert_eq!(scores(&state, &id), [0, 1, 2, 3]);
        state
            .mutate_node_script_array(&id, SCRIPT, "scores", ComponentArrayOp::Remove(0))
            .unwrap();
        assert_eq!(scores(&state, &id), [1, 2, 3]);
        assert!(state.nodes[0].overrides.is_none());
        state.undo();
        assert_eq!(scores(&state, &id), [0, 1, 2, 3]);
        state.undo();
        assert_eq!(scores(&state, &id), [1, 2, 3, 0]);
        state.redo();
        assert_eq!(scores(&state, &id), [0, 1, 2, 3]);
        let before = state.nodes.clone();
        let history = state.history.undo_stack.len();
        assert!(
            state
                .mutate_node_script_array(&id, SCRIPT, "scores", ComponentArrayOp::Remove(99))
                .is_err()
        );
        assert_eq!(state.nodes, before);
        assert_eq!(state.history.undo_stack.len(), history);
    }
}

#[test]
fn instance_script_array_insert_materializes_an_absent_array() {
    let (mut state, _, member) = instance_state();
    state.script_behaviors[0]
        .descriptor
        .fields
        .iter_mut()
        .find(|field| field.name == "scores")
        .unwrap()
        .default_value = None;
    for node in &mut state.node_asset_sources.get_mut(SOURCE).unwrap().nodes {
        node.scripts
            .get_mut(SCRIPT)
            .unwrap()
            .as_table_mut()
            .unwrap()
            .remove("scores");
    }
    state.rebuild_expanded();
    state.select_node(&member);
    state
        .mutate_selected_node_script_array(SCRIPT, "scores", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(scores(&state, &member), [0]);
    state.undo();
    assert!(
        expanded(&state, &member).scripts[SCRIPT]
            .get("scores")
            .is_none()
    );
    assert!(state.nodes[0].overrides.is_none());
}
