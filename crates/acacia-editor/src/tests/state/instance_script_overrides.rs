use super::instance_script_fields::instance_state;
use super::instance_script_references::reference_instance_state;
use super::*;

const SCRIPT: &str = "Game.Mover";

fn value(state: &EditorState, id: &str, field: &str) -> acacia_binary::Value {
    state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == id)
        .unwrap()
        .scripts[SCRIPT][field]
        .clone()
}

#[test]
fn instance_script_overrides_mark_scalar_nested_and_array_rows() {
    let (mut state, _, member) = instance_state();
    state.select_node(&member);
    state
        .set_node_script_field(&member, SCRIPT, "speed", "9")
        .unwrap();
    state
        .set_node_script_field(&member, SCRIPT, "settings.gain", "7")
        .unwrap();
    state
        .mutate_node_script_array(
            &member,
            SCRIPT,
            "scores",
            ComponentArrayOp::Move { from: 0, to: 1 },
        )
        .unwrap();
    let snapshot = state.snapshot();
    let row = |key| {
        snapshot
            .inspector_fields
            .iter()
            .find(|row| row.is_script && row.field_key == key)
            .unwrap()
    };
    assert!(row("speed").editable);
    assert!(row("speed").is_overridden);
    assert_eq!(row("speed").revert_value.as_deref(), Some("3.500"));
    assert!(row("settings.gain").editable);
    assert!(row("settings.gain").is_overridden);
    assert!(!row("settings.enabled").is_overridden);
    assert_eq!(row("scores").editor_kind, "array-header");
    assert!(row("scores").editable);
    assert!(
        row("scores").is_overridden,
        "moving elements changes the array despite the same length"
    );
    assert!(row("scores[0]").editable);
    assert!(row("scores[0]").is_overridden);
    assert!(
        snapshot
            .inspector_sections
            .iter()
            .find(|section| section.component == SCRIPT)
            .unwrap()
            .is_modified
    );
}

#[test]
fn instance_script_overrides_revert_one_field_and_keep_sibling_edits() {
    let (_, root, member) = instance_state();
    for id in [member, root] {
        let (mut state, _, _) = instance_state();
        state
            .set_node_script_field(&id, SCRIPT, "speed", "9")
            .unwrap();
        state
            .set_node_script_field(&id, SCRIPT, "loops", "8")
            .unwrap();
        let history = state.history.undo_stack.len();
        state
            .revert_instance_property(&id, SCRIPT, "speed")
            .unwrap();
        assert_eq!(state.history.undo_stack.len(), history + 1);
        assert_eq!(value(&state, &id, "speed").as_float(), Some(3.5));
        assert_eq!(value(&state, &id, "loops").as_integer(), Some(8));
        state.undo();
        assert_eq!(value(&state, &id, "speed").as_float(), Some(9.0));
        state.redo();
        assert_eq!(value(&state, &id, "speed").as_float(), Some(3.5));
        state
            .revert_instance_property(&id, SCRIPT, "loops")
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
        state
            .set_node_script_field(&id, SCRIPT, "settings.gain", "7")
            .unwrap();
        state
            .set_node_script_field(&id, SCRIPT, "settings.enabled", "false")
            .unwrap();
        state
            .revert_instance_property(&id, SCRIPT, "settings.gain")
            .unwrap();
        assert_eq!(value(&state, &id, "settings")["gain"].as_float(), Some(2.0));
        assert_eq!(
            value(&state, &id, "settings")["enabled"].as_bool(),
            Some(false)
        );
        state
            .revert_instance_property(&id, SCRIPT, "settings.enabled")
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
        state
            .set_node_script_field(&id, SCRIPT, "scores[1]", "42")
            .unwrap();
        state
            .revert_instance_property(&id, SCRIPT, "scores[1]")
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
        state
            .mutate_node_script_array(&id, SCRIPT, "scores", ComponentArrayOp::Insert)
            .unwrap();
        state
            .revert_instance_property(&id, SCRIPT, "scores")
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
    }
}

#[test]
fn instance_script_overrides_revert_all_restores_root_and_member_in_one_step() {
    let (mut state, root, member) = instance_state();
    state
        .set_node_script_field(&root, SCRIPT, "speed", "9")
        .unwrap();
    state
        .set_node_script_field(&member, SCRIPT, "loops", "8")
        .unwrap();
    let history = state.history.undo_stack.len();
    state.revert_all_instance_overrides(&member).unwrap();
    assert_eq!(state.history.undo_stack.len(), history + 1);
    assert!(state.nodes[0].overrides.is_none());
    assert_eq!(value(&state, &root, "speed").as_float(), Some(3.5));
    assert_eq!(value(&state, &member, "loops").as_integer(), Some(2));
    state.undo();
    assert_eq!(value(&state, &root, "speed").as_float(), Some(9.0));
    assert_eq!(value(&state, &member, "loops").as_integer(), Some(8));
}

#[test]
fn instance_script_overrides_revert_reference_fields_and_preserve_other_roles() {
    let (mut state, _, member, friendly) = reference_instance_state();
    let script = "Game.OwnerScript";
    state
        .set_node_script_reference_type(&member, script, "target", None)
        .unwrap();
    state
        .set_node_script_reference_type(&member, script, "holder.target", Some(friendly))
        .unwrap();
    state
        .set_node_script_reference_type(&member, script, "targets[0]", Some(friendly))
        .unwrap();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    let other = node.scripts[script]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    let array_role = node.scripts[script]["targets"][0].as_integer().unwrap() as u64;
    state
        .revert_instance_property(&member, script, "target")
        .unwrap();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    assert_eq!(node.scripts[script]["target"].as_integer(), Some(3));
    assert_eq!(node.refs.get(3).unwrap().type_id(), friendly);
    assert_ne!(
        other, 3,
        "a new role must not reuse a source reference's identity"
    );
    assert_ne!(
        array_role, 3,
        "a collection role must not reuse a source reference's identity"
    );
    assert_eq!(
        node.scripts[script]["holder"]["target"].as_integer(),
        Some(other as i64)
    );
    assert_eq!(node.refs.get(other).unwrap().type_id(), friendly);
    assert_eq!(
        node.scripts[script]["targets"][0].as_integer(),
        Some(array_role as i64)
    );
    state
        .revert_instance_property(&member, script, "targets[0]")
        .unwrap();
    state
        .revert_instance_property(&member, script, "holder.target")
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());
}

#[test]
fn instance_script_overrides_edit_missing_nested_fields_and_keep_siblings_on_revert() {
    for missing_parent in [true, false] {
        let (mut state, _, member) = instance_state();
        for node in &mut state
            .node_asset_sources
            .get_mut("node_asset://script-fields")
            .unwrap()
            .nodes
        {
            let table = node
                .scripts
                .get_mut(SCRIPT)
                .unwrap()
                .as_table_mut()
                .unwrap();
            if missing_parent {
                table.remove("settings");
            } else {
                table
                    .get_mut("settings")
                    .unwrap()
                    .as_table_mut()
                    .unwrap()
                    .remove("gain");
            }
        }
        state.rebuild_expanded();
        state
            .set_node_script_field(&member, SCRIPT, "settings.gain", "9")
            .unwrap();
        state
            .set_node_script_field(&member, SCRIPT, "settings.enabled", "false")
            .unwrap();
        state
            .revert_instance_property(&member, SCRIPT, "settings.gain")
            .unwrap();
        assert_eq!(
            value(&state, &member, "settings")["enabled"].as_bool(),
            Some(false)
        );
        state
            .revert_instance_property(&member, SCRIPT, "settings.enabled")
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
    }
}

#[test]
fn instance_script_overrides_drop_when_a_missing_source_field_returns_to_its_default() {
    let (mut state, _, member) = instance_state();
    for node in &mut state
        .node_asset_sources
        .get_mut("node_asset://script-fields")
        .unwrap()
        .nodes
    {
        node.scripts
            .get_mut(SCRIPT)
            .unwrap()
            .as_table_mut()
            .unwrap()
            .remove("speed");
    }
    state.rebuild_expanded();
    state
        .set_node_script_field(&member, SCRIPT, "speed", "9")
        .unwrap();
    state
        .set_node_script_field(&member, SCRIPT, "speed", "3.5")
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());
}

#[test]
fn instance_script_overrides_compare_numeric_source_values_using_the_declared_type() {
    for (ty, stored, text) in [
        (FieldType::F32, acacia_binary::Value::Integer(3), "3"),
        (
            FieldType::Vec3,
            acacia_binary::Value::Array(
                vec![1, 2, 3]
                    .into_iter()
                    .map(acacia_binary::Value::Integer)
                    .collect(),
            ),
            "1, 2, 3",
        ),
    ] {
        let (mut state, _, member) = instance_state();
        state.script_behaviors[0]
            .descriptor
            .fields
            .iter_mut()
            .find(|field| field.name == "speed")
            .unwrap()
            .ty = ty;
        for node in &mut state
            .node_asset_sources
            .get_mut("node_asset://script-fields")
            .unwrap()
            .nodes
        {
            node.scripts
                .get_mut(SCRIPT)
                .unwrap()
                .as_table_mut()
                .unwrap()
                .insert("speed".to_string(), stored.clone());
        }
        state.rebuild_expanded();
        state
            .set_node_script_field(&member, SCRIPT, "speed", text)
            .unwrap();
        assert!(state.nodes[0].overrides.is_none());
    }
}

#[test]
fn instance_script_overrides_mutate_an_implicit_array_default_and_prune_it() {
    let (mut state, _, member) = instance_state();
    for node in &mut state
        .node_asset_sources
        .get_mut("node_asset://script-fields")
        .unwrap()
        .nodes
    {
        node.scripts
            .get_mut(SCRIPT)
            .unwrap()
            .as_table_mut()
            .unwrap()
            .remove("scores");
    }
    state.rebuild_expanded();
    state
        .mutate_node_script_array(&member, SCRIPT, "scores", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(
        value(&state, &member, "scores"),
        acacia_binary::Value::Array(
            vec![1, 2, 3, 0]
                .into_iter()
                .map(acacia_binary::Value::Integer)
                .collect()
        )
    );
    state
        .mutate_node_script_array(&member, SCRIPT, "scores", ComponentArrayOp::Remove(3))
        .unwrap();
    assert!(state.nodes[0].overrides.is_none());
}

#[test]
fn instance_script_overrides_revert_a_reference_whose_source_id_is_reused() {
    let (mut state, _, member, friendly) = reference_instance_state();
    let script = "Game.OwnerScript";
    let enemy = direct_reference_contract().implementers[0].type_id;
    state
        .set_node_script_reference_type(&member, script, "target", None)
        .unwrap();
    state
        .set_node_script_reference_type(&member, script, "holder.target", Some(enemy))
        .unwrap();
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap()
        .clone();
    let held = effective.scripts[script]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    let mut refs = SerializedReferenceTable::new();
    for (rid, entry) in effective.refs.entries() {
        refs.insert(if rid == held { 3 } else { rid }, entry.clone())
            .unwrap();
    }
    let key = state.expansion[&member].source_node_key.clone();
    let delta = state.nodes[0]
        .overrides
        .as_mut()
        .unwrap()
        .get_mut("nodes")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .get_mut(&key)
        .unwrap()
        .as_table_mut()
        .unwrap();
    delta.insert("refs".to_string(), acacia_binary::to_value(refs).unwrap());
    delta
        .get_mut("scripts")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .get_mut(script)
        .unwrap()
        .as_table_mut()
        .unwrap()
        .get_mut("holder")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert("target".to_string(), acacia_binary::Value::Integer(3));
    state.rebuild_expanded();
    state
        .revert_instance_property(&member, script, "target")
        .unwrap();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    assert_eq!(node.scripts[script]["target"].as_integer(), Some(3));
    assert_eq!(node.refs.get(3).unwrap().type_id(), friendly);
    let other = node.scripts[script]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    assert_ne!(other, 3);
    assert_eq!(node.refs.get(other).unwrap().type_id(), enemy);
    state.undo();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    assert_eq!(node.scripts[script]["target"].as_integer(), Some(0));
    assert_eq!(node.refs.get(3).unwrap().type_id(), enemy);
    state.redo();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    assert_eq!(node.refs.get(3).unwrap().type_id(), friendly);
}

#[test]
fn instance_script_overrides_reference_revert_preserves_component_reference_edits() {
    let (state, _, enemy, friendly) = graph_reference_component_and_script_state();
    let (mut state, _, member, _) =
        super::instance_script_references::instance_from_reference_state(state, friendly);
    let script = "Game.OwnerScript";
    state
        .set_node_script_reference_type(&member, script, "target", None)
        .unwrap();
    state
        .set_node_component_reference_type(&member, "Owner", "target", None)
        .unwrap();
    state
        .set_node_component_reference_type(&member, "Owner", "holder.target", Some(enemy))
        .unwrap();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    let held = node.components["Owner"]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    let mut refs = SerializedReferenceTable::new();
    for (rid, entry) in node.refs.entries() {
        refs.insert(if rid == held { 3 } else { rid }, entry.clone())
            .unwrap();
    }
    let key = state.expansion[&member].source_node_key.clone();
    let overrides = state.nodes[0].overrides.as_mut().unwrap();
    super::super::node_instance_overrides::set_override_refs(
        overrides,
        &key,
        acacia_binary::to_value(refs).unwrap(),
    );
    super::super::node_instance_overrides::set_override_owner_field(
        overrides,
        &key,
        "components",
        "Owner",
        "holder",
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "target".to_string(),
            acacia_binary::Value::Integer(3),
        )])),
    );
    state.rebuild_expanded();
    state
        .revert_instance_property(&member, script, "target")
        .unwrap();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    assert_eq!(node.refs.get(3).unwrap().type_id(), friendly);
    assert_eq!(node.scripts[script]["target"].as_integer(), Some(3));
    assert_eq!(node.components["Owner"]["target"].as_integer(), Some(0));
    let other = node.components["Owner"]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    assert_ne!(other, 3);
    assert_eq!(node.refs.get(other).unwrap().type_id(), enemy);
}

#[test]
fn instance_script_overrides_reference_revert_restores_cycles_and_preserves_the_changed_graph() {
    let (mut state, _, enemy, friendly) = graph_reference_script_state();
    let script = "Game.OwnerScript";
    let mut refs = SerializedReferenceTable::new();
    refs.insert(1, direct_reference_entry("Game.EnemyTarget", 10, 0))
        .unwrap();
    refs.insert(3, direct_reference_entry("Game.FriendlyTarget", 20, 4))
        .unwrap();
    refs.insert(4, direct_reference_entry("Game.FriendlyTarget", 21, 3))
        .unwrap();
    state.nodes[0].refs = refs;
    state.nodes[0]
        .scripts
        .get_mut(script)
        .unwrap()
        .as_table_mut()
        .unwrap()
        .get_mut("holder")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .insert("target".to_string(), acacia_binary::Value::Integer(3));
    let (mut state, _, member, _) =
        super::instance_script_references::instance_from_reference_state(state, friendly);
    state
        .set_node_script_reference_type(&member, script, "target", None)
        .unwrap();
    let mut refs = SerializedReferenceTable::new();
    refs.insert(1, direct_reference_entry("Game.EnemyTarget", 10, 0))
        .unwrap();
    refs.insert(3, direct_reference_entry("Game.FriendlyTarget", 20, 4))
        .unwrap();
    refs.insert(4, direct_reference_entry("Game.EnemyTarget", 11, 0))
        .unwrap();
    let key = state.expansion[&member].source_node_key.clone();
    super::super::node_instance_overrides::set_override_refs(
        state.nodes[0].overrides.as_mut().unwrap(),
        &key,
        acacia_binary::to_value(refs).unwrap(),
    );
    state.rebuild_expanded();
    state
        .revert_instance_property(&member, script, "target")
        .unwrap();
    let node = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == member)
        .unwrap();
    let next = |rid| {
        u64::from_le_bytes(
            node.refs.get(rid).unwrap().fixed()[8..16]
                .try_into()
                .unwrap(),
        )
    };
    assert_eq!(node.refs.get(3).unwrap().type_id(), friendly);
    assert_eq!(node.refs.get(4).unwrap().type_id(), friendly);
    assert_eq!(next(3), 4);
    assert_eq!(next(4), 3);
    let other = node.scripts[script]["holder"]["target"]
        .as_integer()
        .unwrap() as u64;
    assert_ne!(other, 3);
    assert_eq!(node.refs.get(other).unwrap().type_id(), friendly);
    assert_eq!(node.refs.get(next(other)).unwrap().type_id(), enemy);
    assert_eq!(node.refs.get(next(other)).unwrap().fixed()[0], 11);
}
