use super::*;

#[test]
fn instance_reference_revert_keeps_an_added_entry_still_reachable_from_another_role() {
    let (mut state, _, _, friendly_id) = graph_reference_component_state();
    let source = graph_reference_node_asset_file(&state.nodes[0]);
    let path = "node_asset://graph-reference-shared";
    state.set_nodes(Vec::new());
    state.node_asset_sources.insert(path.to_string(), source);
    let instance_id = state.instantiate_node_asset(path, None).unwrap();
    state
        .set_node_component_reference_type(
            &instance_id,
            "Owner",
            "aggregate_targets[0].Holder.Target",
            Some(friendly_id),
        )
        .unwrap();

    let authored = state
        .nodes
        .iter_mut()
        .find(|node| node.id == instance_id)
        .unwrap();
    let overrides = authored.overrides.as_mut().unwrap();
    let components = overrides
        .get_mut("components")
        .and_then(acacia_binary::Value::as_table_mut)
        .unwrap();
    let owner = components
        .get_mut("Owner")
        .and_then(acacia_binary::Value::as_table_mut)
        .unwrap();
    owner.insert("target".to_string(), acacia_binary::Value::Integer(2));
    state.rebuild_expanded();

    state
        .revert_instance_property(&instance_id, "Owner", "aggregate_targets[0].Holder.Target")
        .unwrap();
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert_eq!(
        effective.components["Owner"]["target"].as_integer(),
        Some(2)
    );
    assert_eq!(effective.refs.get(2).unwrap().type_id(), friendly_id);
    let overrides = state
        .nodes
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap()
        .overrides
        .as_ref()
        .unwrap();
    assert!(overrides.contains_key("refs"));
}

#[test]
fn instance_reference_collection_edit_and_gc_share_one_atomic_override_command() {
    let (mut state, _, _, friendly_id) = graph_reference_component_state();
    let source = graph_reference_node_asset_file(&state.nodes[0]);
    let path = "node_asset://graph-reference-collection";
    state.set_nodes(Vec::new());
    state.node_asset_sources.insert(path.to_string(), source);
    let instance_id = state.instantiate_node_asset(path, None).unwrap();
    state
        .set_node_component_reference_type(&instance_id, "Owner", "targets[0]", Some(friendly_id))
        .unwrap();
    let history_before = state.history.undo_stack.len();
    state
        .mutate_node_component_array(&instance_id, "Owner", "targets", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 1);
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert_eq!(
        effective.components["Owner"]["targets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    assert_eq!(effective.refs.get(2).unwrap().type_id(), friendly_id);
    let overrides = state.nodes[0].overrides.as_ref().unwrap();
    assert!(overrides.contains_key("refs"));

    state.undo();
    assert_eq!(
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .components["Owner"]["targets"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    state.redo();
    let rid_index = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap()
        .components["Owner"]["targets"]
        .as_array()
        .unwrap()
        .iter()
        .position(|value| value.as_integer() == Some(2))
        .unwrap();
    state
        .mutate_node_component_array(
            &instance_id,
            "Owner",
            "targets",
            ComponentArrayOp::Remove(rid_index),
        )
        .unwrap();
    assert!(
        state.nodes[0].overrides.is_none(),
        "returning the collection and swept refs to baseline prunes both deltas"
    );
    assert!(
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .refs
            .get(2)
            .is_none()
    );
    state.undo();
    assert_eq!(
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .refs
            .get(2)
            .unwrap()
            .type_id(),
        friendly_id
    );
}

#[test]
fn instance_component_remove_and_reset_sweep_refs_in_the_same_override_command() {
    let (mut state, _, _, _) = graph_reference_component_state();
    let source = graph_reference_node_asset_file(&state.nodes[0]);
    let path = "node_asset://graph-reference-owner-structure";
    state.set_nodes(Vec::new());
    state.node_asset_sources.insert(path.to_string(), source);
    let instance_id = state.instantiate_node_asset(path, None).unwrap();
    let history_before = state.history.undo_stack.len();
    state
        .remove_component_from_node(&instance_id, "Owner")
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 1);
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert!(!effective.components.contains_key("Owner"));
    assert!(effective.refs.is_empty());
    state.undo();
    assert!(
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .components
            .contains_key("Owner")
    );
    state.redo();
    assert!(
        !state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .components
            .contains_key("Owner")
    );

    state.undo();
    state
        .reset_component_on_node(&instance_id, "Owner")
        .unwrap();
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert_eq!(
        effective.components["Owner"]["target"].as_integer(),
        Some(0)
    );
    assert_eq!(
        effective.components["Owner"]["shared_a"].as_integer(),
        Some(0)
    );
    assert!(effective.refs.is_empty());
    state.undo();
    assert_eq!(
        state
            .expanded_nodes()
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .components["Owner"]["target"]
            .as_integer(),
        Some(3)
    );
}

#[test]
fn instance_script_detach_sweeps_refs_and_round_trips_structural_override() {
    let (mut state, _, _, _) = graph_reference_script_state();
    let source = graph_reference_node_asset_file(&state.nodes[0]);
    let path = "node_asset://graph-reference-script-structure";
    state.set_nodes(Vec::new());
    state.node_asset_sources.insert(path.to_string(), source);
    let instance_id = state.instantiate_node_asset(path, None).unwrap();
    state
        .detach_script_from_node(&instance_id, "Game.OwnerScript")
        .unwrap();
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert!(!effective.scripts.contains_key("Game.OwnerScript"));
    assert!(effective.refs.is_empty());
    let (_, applied) = state
        .applied_node_asset_file_for_instance(&instance_id)
        .unwrap();
    assert!(!applied.nodes[0].scripts.contains_key("Game.OwnerScript"));
    assert!(applied.nodes[0].refs.is_empty());
    state.undo();
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert!(effective.scripts.contains_key("Game.OwnerScript"));
    assert!(!effective.refs.is_empty());
}

#[test]
fn direct_reference_component_picker_is_closed_and_mutates_atomically() {
    let (mut state, node_id, enemy_id, friendly_id) = direct_reference_component_state();
    state.select_node(&node_id);
    let snapshot = state.snapshot();
    let target = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.component == "Owner" && field.field_key == "target")
        .unwrap();
    assert_eq!(target.editor_kind, "reference-type");
    assert!(target.editable);
    assert_eq!(
        target.enum_variants,
        ["None", "Game.EnemyTarget", "Game.FriendlyTarget"]
    );
    assert_eq!(
        target.option_values,
        ["0", &enemy_id.to_string(), &friendly_id.to_string()]
    );
    let targets = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.component == "Owner" && field.field_key == "targets")
        .unwrap();
    assert_eq!(targets.editor_kind, "array-header");
    assert!(targets.editable);
    let first_target = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.component == "Owner" && field.field_key == "targets[0]")
        .unwrap();
    assert_eq!(first_target.editor_kind, "reference-type");
    assert!(first_target.editable);

    state
        .set_node_component_reference_type(&node_id, "Owner", "target", Some(friendly_id))
        .unwrap();
    let node = &state.nodes[0];
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(2)
    );
    assert_eq!(node.refs.len(), 2);
    assert_eq!(
        node.refs.get(1).unwrap().fixed(),
        direct_reference_defaults("Game.EnemyTarget", 10).fixed
    );
    let created = node.refs.get(2).unwrap();
    let defaults = direct_reference_defaults("Game.FriendlyTarget", 20);
    assert_eq!(created.type_id(), friendly_id);
    assert_eq!(created.fixed(), defaults.fixed);
    assert_eq!(created.dynamic(), &defaults.dynamic);
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["shared_a"].as_integer(),
        Some(1)
    );
    assert_eq!(
        node.components["Owner"].as_table().unwrap()["shared_b"].as_integer(),
        Some(1)
    );

    let history_len = state.history.undo_stack.len();
    state
        .set_node_component_reference_type(&node_id, "Owner", "target", Some(friendly_id))
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_len);
    assert_eq!(state.nodes[0].refs.len(), 2);

    state.undo();
    assert_eq!(
        state.nodes[0].components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(0)
    );
    assert_eq!(state.nodes[0].refs.len(), 1);
    state.redo();
    assert_eq!(state.nodes[0].refs.len(), 2);
    assert_eq!(state.nodes[0].refs.get(2).unwrap().type_id(), friendly_id);

    state
        .set_node_component_reference_type(&node_id, "Owner", "target", None)
        .unwrap();
    assert_eq!(
        state.nodes[0].components["Owner"].as_table().unwrap()["target"].as_integer(),
        Some(0)
    );
    assert_eq!(
        state.nodes[0].refs.len(),
        1,
        "clearing collects the unreachable entry while preserving shared RID 1"
    );
}

#[test]
fn direct_reference_component_picker_rejects_invalid_type_and_missing_metadata() {
    let (mut state, node_id, _, _) = direct_reference_component_state();
    let before = state.nodes[0].clone();
    let invalid = state
        .set_node_component_reference_type(&node_id, "Owner", "target", Some(42))
        .expect_err("contract-external type must fail");
    assert!(matches!(
        invalid,
        EditorStateError::InvalidComponentInput { message, .. }
            if message.contains("is not an implementer")
    ));
    assert_eq!(state.nodes[0], before);
    assert!(state.history.undo_stack.is_empty());

    let friendly_id = direct_reference_contract().implementers[1].type_id;
    state.set_reference_editor_metadata(SerializedReferenceEditorMetadata::from_field_map(
        &FieldMapResource::new(),
    ));
    let missing = state
        .set_node_component_reference_type(&node_id, "Owner", "target", Some(friendly_id))
        .expect_err("missing field-map metadata must fail");
    assert!(matches!(
        missing,
        EditorStateError::InvalidComponentInput { message, .. }
            if message.contains("no serialized owner layout")
    ));
    assert_eq!(state.nodes[0], before);
    assert!(state.history.undo_stack.is_empty());
}

#[test]
fn direct_reference_script_picker_writes_the_script_table_and_rejects_non_role_paths() {
    let contract = direct_reference_contract();
    let enemy_id = contract.implementers[0].type_id;
    let friendly_id = contract.implementers[1].type_id;
    let behavior = {
        let mut behavior = ScriptBehaviorEntry::managed(
            "Game.OwnerScript".to_string(),
            "OwnerScript".to_string(),
            xxhash_rust::xxh64::xxh64(b"Game.OwnerScript", 0),
            0,
            ScriptDimension::General,
        )
        .unwrap();
        behavior.descriptor.fields = vec![acacia_api_desc::field_descriptor!(
            "target",
            "Target",
            FieldType::Reference { contract },
        )];
        behavior
    };
    let node_id = Uuid::new_v4().to_string();
    let mut node = Node::new(&node_id, "Script Owner");
    node.scripts.insert(
        "Game.OwnerScript".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::from_iter([(
            "target".to_string(),
            acacia_binary::Value::Integer(0),
        )])),
    );
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_script_behavior_manifest(vec![behavior], None);
    state.set_reference_editor_metadata(direct_reference_metadata_for_fields(
        "Game.OwnerScript",
        &["target"],
        &[],
    ));
    state.set_nodes(vec![node]);
    state.select_node(&node_id);

    let row = state
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.is_script && field.field_key == "target")
        .unwrap();
    assert_eq!(row.editor_kind, "reference-type");
    assert_eq!(
        row.option_values,
        ["0", &enemy_id.to_string(), &friendly_id.to_string()]
    );

    state
        .set_node_script_reference_type(&node_id, "Game.OwnerScript", "target", Some(enemy_id))
        .unwrap();
    assert_eq!(
        state.nodes[0].scripts["Game.OwnerScript"]
            .as_table()
            .unwrap()["target"]
            .as_integer(),
        Some(1)
    );
    assert_eq!(state.nodes[0].refs.get(1).unwrap().type_id(), enemy_id);

    let nested = state
        .set_node_script_reference_type(
            &node_id,
            "Game.OwnerScript",
            "target.child",
            Some(enemy_id),
        )
        .expect_err("a path below a scalar reference is not a role");
    assert!(matches!(
        nested,
        EditorStateError::InvalidComponentInput { message, .. }
            if message.contains("does not resolve to a serialized-reference role")
    ));
}
