use super::*;

#[test]
fn component_remove_and_reset_sweep_only_their_unreachable_cycle_with_exact_undo() {
    let (mut state, node_id, _, _) = graph_reference_component_and_script_state();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .components
        .get_mut("Owner")
        .unwrap()["holder"]
        .as_table_mut()
        .unwrap()
        .insert("target".to_string(), acacia_binary::Value::Integer(4));
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .refs
        .insert(4, direct_reference_entry("Game.EnemyTarget", 10, 5))
        .unwrap();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .refs
        .insert(5, direct_reference_entry("Game.FriendlyTarget", 20, 4))
        .unwrap();
    state.rebuild_expanded();
    let before = state.nodes[0].clone();

    state.remove_component_from_node(&node_id, "Owner").unwrap();
    assert!(!state.nodes[0].components.contains_key("Owner"));
    assert!(state.nodes[0].refs.get(4).is_none() && state.nodes[0].refs.get(5).is_none());
    assert!(state.nodes[0].refs.get(1).is_some() && state.nodes[0].refs.get(3).is_some());
    state.undo();
    assert_eq!(state.nodes[0], before);
    state.redo();
    assert!(state.nodes[0].refs.get(4).is_none());

    state.undo();
    state.reset_component_on_node(&node_id, "Owner").unwrap();
    assert!(state.nodes[0].refs.get(4).is_none() && state.nodes[0].refs.get(5).is_none());
    assert!(state.nodes[0].refs.get(1).is_some() && state.nodes[0].refs.get(3).is_some());
    state.undo();
    assert_eq!(state.nodes[0], before);
}

#[test]
fn script_detach_sweeps_only_its_unreachable_cycle_and_undo_restores_it() {
    let (mut state, node_id, _, _) = graph_reference_component_and_script_state();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .scripts
        .get_mut("Game.OwnerScript")
        .unwrap()["holder"]
        .as_table_mut()
        .unwrap()
        .insert("target".to_string(), acacia_binary::Value::Integer(4));
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .refs
        .insert(4, direct_reference_entry("Game.EnemyTarget", 10, 5))
        .unwrap();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .refs
        .insert(5, direct_reference_entry("Game.FriendlyTarget", 20, 4))
        .unwrap();
    state.rebuild_expanded();
    let before = state.nodes[0].clone();
    state.detach_script_from_node(&node_id, "Game.OwnerScript").unwrap();
    assert!(!state.nodes[0].scripts.contains_key("Game.OwnerScript"));
    assert!(state.nodes[0].refs.get(4).is_none() && state.nodes[0].refs.get(5).is_none());
    assert!(state.nodes[0].refs.get(1).is_some() && state.nodes[0].refs.get(3).is_some());
    state.undo();
    assert_eq!(state.nodes[0], before);
}

#[test]
fn script_reference_collection_mutations_use_the_same_canonical_graph_command() {
    let (mut state, node_id, _, friendly_id) = graph_reference_script_state();
    state
        .set_node_script_reference_type(&node_id, "Game.OwnerScript", "targets[0]", Some(friendly_id))
        .unwrap();
    let refs_before = state.nodes[0].refs.clone();
    let history_before = state.history.undo_stack.len();
    state
        .mutate_node_script_array(&node_id, "Game.OwnerScript", "targets", ComponentArrayOp::Insert)
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 1);
    assert_eq!(state.nodes[0].refs, refs_before);
    assert_eq!(
        state.nodes[0].scripts["Game.OwnerScript"]["targets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    state
        .mutate_node_script_array(
            &node_id,
            "Game.OwnerScript",
            "dictionary_targets",
            ComponentArrayOp::Insert,
        )
        .unwrap();
    assert_eq!(
        state.nodes[0].scripts["Game.OwnerScript"]["dictionary_targets"]
            .as_array()
            .unwrap()
            .len(),
        2
    );
    state.undo();
    assert_eq!(
        state.nodes[0].scripts["Game.OwnerScript"]["dictionary_targets"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
}

#[test]
fn graph_reference_picker_threads_fixed_nested_and_all_dynamic_role_paths() {
    let (mut state, node_id, enemy_id, friendly_id) = graph_reference_component_state();
    state.select_node(&node_id);
    let snapshot = state.snapshot();
    let role_paths = snapshot
        .inspector_fields
        .iter()
        .filter(|field| field.component == "Owner" && field.editor_kind == "reference-type")
        .map(|field| field.field_key.as_str())
        .collect::<std::collections::BTreeSet<_>>();
    for expected in [
        "target",
        "shared_a",
        "shared_b",
        "holder.target",
        "targets[0]",
        "list_targets[0]",
        "dictionary_targets[0].Value",
        "set_targets[0]",
        "aggregate_targets[0].Holder.Target",
    ] {
        assert!(role_paths.contains(expected), "missing role row {expected}");
    }
    for path in [
        "targets[0]",
        "dictionary_targets[0].Value",
        "aggregate_targets[0].Holder.Target",
    ] {
        assert_eq!(
            snapshot
                .inspector_fields
                .iter()
                .find(|field| field.field_key == path)
                .unwrap()
                .array_index,
            0,
            "{path} keeps its structural collection index"
        );
    }

    let history_before = state.history.undo_stack.len();
    for (path, type_id) in [
        ("holder.target", friendly_id),
        ("targets[0]", enemy_id),
        ("list_targets[0]", friendly_id),
        ("dictionary_targets[0].Value", enemy_id),
        ("set_targets[0]", friendly_id),
        ("aggregate_targets[0].Holder.Target", enemy_id),
    ] {
        state
            .set_node_component_reference_type(&node_id, "Owner", path, Some(type_id))
            .unwrap();
    }

    let owner = state.nodes[0].components["Owner"].as_table().unwrap();
    assert_eq!(owner["holder"]["target"].as_integer(), Some(2));
    assert_eq!(owner["targets"][0].as_integer(), Some(4));
    assert_eq!(owner["list_targets"][0].as_integer(), Some(5));
    assert_eq!(owner["dictionary_targets"][0]["Value"].as_integer(), Some(6));
    assert_eq!(owner["set_targets"][0].as_integer(), Some(7));
    assert_eq!(owner["aggregate_targets"][0]["Holder"]["Target"].as_integer(), Some(8));
    assert_eq!(owner["aggregate_targets"][0]["Weight"].as_integer(), Some(7));
    assert_eq!(
        state.nodes[0].refs.get(1).unwrap().fixed(),
        direct_reference_defaults("Game.EnemyTarget", 10).fixed
    );
    assert_eq!(
        state.nodes[0].refs.get(3).unwrap().fixed(),
        direct_reference_defaults("Game.FriendlyTarget", 20).fixed
    );
    assert_eq!(state.nodes[0].refs.get(2).unwrap().type_id(), friendly_id);
    assert_eq!(state.nodes[0].refs.get(8).unwrap().type_id(), enemy_id);
    assert_eq!(state.history.undo_stack.len(), history_before + 6);

    state
        .set_node_component_reference_type(&node_id, "Owner", "dictionary_targets[0].Value", None)
        .unwrap();
    assert_eq!(
        state.nodes[0].components["Owner"]["dictionary_targets"][0]["Value"].as_integer(),
        Some(0)
    );
    assert_eq!(
        state.nodes[0].refs.len(),
        7,
        "null mark-sweeps the now-unreachable entry"
    );
    state.undo();
    assert_eq!(
        state.nodes[0].components["Owner"]["dictionary_targets"][0]["Value"].as_integer(),
        Some(6)
    );
}

#[test]
fn picker_mark_sweep_preserves_reachable_cycles_and_collects_orphan_cycles() {
    let (mut state, node_id, enemy_id, friendly_id) = graph_reference_component_state();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .components
        .get_mut("Owner")
        .unwrap()
        .as_table_mut()
        .unwrap()
        .get_mut("holder")
        .and_then(acacia_binary::Value::as_table_mut)
        .unwrap()
        .insert("target".to_string(), acacia_binary::Value::Integer(4));
    for (rid, entry) in [
        (4, direct_reference_entry("Game.EnemyTarget", 10, 5)),
        (5, direct_reference_entry("Game.FriendlyTarget", 20, 4)),
        (8, direct_reference_entry("Game.EnemyTarget", 10, 9)),
        (9, direct_reference_entry("Game.FriendlyTarget", 20, 8)),
    ] {
        std::sync::Arc::make_mut(&mut state.nodes[0])
            .refs
            .insert(rid, entry)
            .unwrap();
    }
    state.rebuild_expanded();

    state
        .set_node_component_reference_type(&node_id, "Owner", "targets[0]", Some(enemy_id))
        .unwrap();
    let refs = &state.nodes[0].refs;
    assert_eq!(refs.get(2).unwrap().type_id(), enemy_id);
    assert!(refs.get(4).is_some() && refs.get(5).is_some());
    assert!(refs.get(8).is_none() && refs.get(9).is_none());

    state
        .set_node_component_reference_type(&node_id, "Owner", "holder.target", None)
        .unwrap();
    let refs = &state.nodes[0].refs;
    assert!(refs.get(4).is_none() && refs.get(5).is_none());
    assert_eq!(refs.get(3).unwrap().type_id(), friendly_id);
}

#[test]
fn graph_edit_fails_loudly_when_an_owner_descriptor_is_unknown() {
    let (mut state, node_id, _, friendly_id) = graph_reference_component_state();
    std::sync::Arc::make_mut(&mut state.nodes[0]).components.insert(
        "UnknownOwner".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    state.rebuild_expanded();
    let before = state.nodes[0].clone();
    let error = state
        .set_node_component_reference_type(&node_id, "Owner", "targets[0]", Some(friendly_id))
        .unwrap_err();
    assert!(matches!(
        error,
        EditorStateError::InvalidComponentInput { message, .. }
            if message.contains("reference reachability is unknown")
    ));
    assert_eq!(state.nodes[0], before);
}

#[test]
fn same_type_noop_and_whole_document_pass_collect_preexisting_orphans() {
    let (mut state, node_id, _, friendly_id) = graph_reference_component_state();
    for (rid, entry) in [
        (8, direct_reference_entry("Game.EnemyTarget", 10, 9)),
        (9, direct_reference_entry("Game.FriendlyTarget", 20, 8)),
    ] {
        std::sync::Arc::make_mut(&mut state.nodes[0])
            .refs
            .insert(rid, entry)
            .unwrap();
    }
    state.rebuild_expanded();
    let history_before = state.history.undo_stack.len();
    state
        .set_node_component_reference_type(&node_id, "Owner", "target", Some(friendly_id))
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 1);
    assert!(state.nodes[0].refs.get(8).is_none() && state.nodes[0].refs.get(9).is_none());
    state.undo();
    assert!(state.nodes[0].refs.get(8).is_some() && state.nodes[0].refs.get(9).is_some());

    state.validate_and_sweep_reference_graphs().unwrap();
    assert!(state.nodes[0].refs.get(8).is_none() && state.nodes[0].refs.get(9).is_none());
    let saved = state.to_node_file().unwrap();
    assert!(saved.nodes[0].refs.get(8).is_none() && saved.nodes[0].refs.get(9).is_none());
}

#[test]
fn project_save_boundary_sweeps_preexisting_orphan_cycle_before_writing() {
    let (fixture, _, _, _) = graph_reference_component_state();
    let node = (*fixture.nodes[0]).clone();
    let manifest = fixture.component_manifest.clone().unwrap();
    let temp = tempfile::tempdir().unwrap();
    std::fs::create_dir_all(temp.path().join("assets/worlds")).unwrap();
    let mut state = EditorState::default();
    state.set_project("graph-save", temp.path().display().to_string(), "Ready");
    state.set_component_manifest(manifest);
    state.set_reference_editor_metadata(direct_reference_metadata(&["Game.Owner"]));
    let header = NodeHeader {
        id: Uuid::new_v4(),
        name: "main".to_string(),
        format_version: acacia_node::NODE_FILE_FORMAT,
        settings: NodeSettings::default(),
    };
    state.set_world_document("assets/worlds/main.acacia", &header);
    state.set_nodes(vec![node]);
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .refs
        .insert(8, direct_reference_entry("Game.EnemyTarget", 10, 9))
        .unwrap();
    std::sync::Arc::make_mut(&mut state.nodes[0])
        .refs
        .insert(9, direct_reference_entry("Game.FriendlyTarget", 20, 8))
        .unwrap();
    state.rebuild_expanded();

    crate::project::save_project_world_from_state(&mut state).unwrap();
    assert!(state.nodes[0].refs.get(8).is_none() && state.nodes[0].refs.get(9).is_none());
    let saved: NodeFile =
        toml::from_str(&acacia_node::read_node_file(&temp.path().join("assets/worlds/main.acacia")).unwrap()).unwrap();
    assert!(saved.nodes[0].refs.get(8).is_none() && saved.nodes[0].refs.get(9).is_none());
}

pub(super) fn graph_reference_node_asset_file(node: &Node) -> NodeFile {
    NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "graph_reference_asset".to_string(),
            format_version: acacia_node::NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: vec![node.to_node_data().unwrap()],
    }
}

#[test]
fn instance_graph_reference_edit_apply_revert_and_undo_are_atomic() {
    let (mut state, _, enemy_id, friendly_id) = graph_reference_component_state();
    let source = graph_reference_node_asset_file(&state.nodes[0]);
    let path = "node_asset://graph-reference";
    state.set_nodes(Vec::new());
    state.node_asset_sources.insert(path.to_string(), source);
    let instance_id = state.instantiate_node_asset(path, None).unwrap();
    let history_before = state.history.undo_stack.len();

    state
        .set_node_component_reference_type(
            &instance_id,
            "Owner",
            "aggregate_targets[0].Holder.Target",
            Some(friendly_id),
        )
        .unwrap();
    assert_eq!(state.history.undo_stack.len(), history_before + 1);
    let authored = state.nodes.iter().find(|node| node.id == instance_id).unwrap();
    let overrides = authored.overrides.as_ref().expect("reference delta stored");
    assert!(overrides.contains_key("refs"));
    assert!(
        overrides
            .get("components")
            .and_then(acacia_binary::Value::as_table)
            .and_then(|components| components.get("Owner"))
            .and_then(acacia_binary::Value::as_table)
            .is_some_and(|owner| owner.contains_key("aggregate_targets"))
    );
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert_eq!(
        effective.components["Owner"]["aggregate_targets"][0]["Holder"]["Target"].as_integer(),
        Some(2),
        "allocation uses the fully expanded baseline containing RIDs 1 and 3"
    );
    assert_eq!(effective.refs.get(2).unwrap().type_id(), friendly_id);
    assert_eq!(effective.refs.get(1).unwrap().type_id(), enemy_id);
    assert!(effective.refs.get(3).is_some());

    let (_, applied) = state.applied_node_asset_file_for_instance(&instance_id).unwrap();
    assert_eq!(
        applied.nodes[0].components["Owner"]["aggregate_targets"][0]["Holder"]["Target"].as_integer(),
        Some(2)
    );
    assert_eq!(applied.nodes[0].refs.get(2).unwrap().type_id(), friendly_id);

    state.undo();
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert_eq!(
        effective.components["Owner"]["aggregate_targets"][0]["Holder"]["Target"].as_integer(),
        Some(0)
    );
    assert!(effective.refs.get(2).is_none());
    state.redo();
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

    state
        .revert_instance_property(&instance_id, "Owner", "aggregate_targets[0].Holder.Target")
        .unwrap();
    let authored = state.nodes.iter().find(|node| node.id == instance_id).unwrap();
    assert!(
        authored.overrides.is_none(),
        "root-field and refs deltas prune when both equal the source baseline"
    );
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert!(effective.refs.get(2).is_none());
    assert_eq!(
        effective.components["Owner"]["aggregate_targets"][0]["Holder"]["Target"].as_integer(),
        Some(0)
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
    state.redo();
    assert!(
        state
            .nodes
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .overrides
            .is_none()
    );

    state
        .set_node_component_reference_type(
            &instance_id,
            "Owner",
            "aggregate_targets[0].Holder.Target",
            Some(friendly_id),
        )
        .unwrap();
    let (resolved_path, applied) = state.applied_node_asset_file_for_instance(&instance_id).unwrap();
    state
        .finish_apply_node_asset_overrides(&instance_id, resolved_path, applied)
        .unwrap();
    assert!(
        state
            .nodes
            .iter()
            .find(|node| node.id == instance_id)
            .unwrap()
            .overrides
            .is_none()
    );
    let effective = state
        .expanded_nodes()
        .iter()
        .find(|node| node.id == instance_id)
        .unwrap();
    assert_eq!(effective.refs.get(2).unwrap().type_id(), friendly_id);
    let role = state
        .snapshot()
        .inspector_fields
        .into_iter()
        .find(|field| field.field_key == "aggregate_targets[0].Holder.Target")
        .unwrap();
    assert!(!role.is_overridden);
}
