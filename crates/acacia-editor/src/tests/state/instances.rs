use super::*;

#[test]
fn editor_node_asset_expansion_matches_engine() {
    let node_asset = typed_node_asset_file(100.0);
    let path = "node_asset://typed";
    let instance_id = Uuid::from_u128(0xF00).to_string();
    let instance = instance_node(&instance_id, path, Some(50.0));

    // Editor expansion (in-memory node_asset source, no filesystem).
    let mut state = EditorState::default();
    state
        .node_asset_sources
        .insert(path.to_string(), node_asset.clone());
    state.set_nodes(vec![instance.clone()]);
    let editor_nodes = state.expanded_nodes().to_vec();

    // Engine expansion over the same authored node.
    let file = NodeFile {
        header: NodeHeader {
            id: Uuid::from_u128(0xAAA),
            name: "world".to_string(),
            format_version: 1,
            settings: NodeSettings::default(),
        },
        nodes: vec![instance.to_node_data().unwrap()],
    };
    let (engine_file, _metas) =
        acacia_node::expand_all_instances(file, &mut CloneResolver(node_asset)).unwrap();

    assert_eq!(editor_nodes.len(), engine_file.nodes.len());
    for engine_node in &engine_file.nodes {
        let editor_node = editor_nodes
            .iter()
            .find(|node| node.id == engine_node.id.to_string())
            .expect("editor produced the same expanded node id as the engine");
        assert_eq!(
            editor_node.components, engine_node.components,
            "component merge parity between editor and engine"
        );
    }
}

#[test]
fn instance_override_marks_field_overridden_with_revert_value() {
    let node_asset = typed_node_asset_file(100.0); // baseline gain = 100
    let path = "node_asset://typed";
    let instance_id = Uuid::from_u128(0xF00).to_string();
    let instance = instance_node(&instance_id, path, Some(50.0)); // override gain = 50

    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), node_asset);
    attach_world_document(&mut state);
    state.set_nodes(vec![instance]);
    state.select_node(&instance_id);

    let snapshot = state.snapshot();
    let gain_row = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "gain")
        .expect("gain row present");
    assert!(
        gain_row.is_overridden,
        "gain differs from the node_asset baseline"
    );
    assert!(gain_row.revert_value.is_some());
    assert_ne!(
        gain_row.revert_value.as_deref(),
        Some(gain_row.value.as_str()),
        "revert value is the baseline, not the current value"
    );

    let enabled_row = snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "enabled")
        .expect("enabled row present");
    assert!(
        !enabled_row.is_overridden,
        "enabled matches the node_asset baseline"
    );
    assert!(enabled_row.revert_value.is_none());
}

#[test]
fn instance_override_edit_revert_and_undo() {
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);

    let id = state.instantiate_node_asset(path, None).unwrap();
    // instantiate selects the new instance; it shows the node_asset baseline.
    let baseline_snapshot = state.snapshot();
    let gain = baseline_snapshot
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "gain")
        .expect("gain row");
    assert_eq!(gain.value, "100.000");
    assert!(!gain.is_overridden);

    // Editing the instance records a delta on the authored root.
    state
        .set_selected_node_component_field("TypedSample", "gain", "50")
        .unwrap();
    let authored = state.nodes.iter().find(|n| n.id == id).unwrap();
    let overrides = authored
        .overrides
        .as_ref()
        .expect("override delta recorded");
    assert_eq!(
        overrides
            .get("schema")
            .and_then(acacia_binary::Value::as_integer),
        Some(acacia_node::node_instance::OVERRIDE_SCHEMA),
        "new override deltas use the sole V1 schema"
    );
    let overridden = state.snapshot();
    let gain = overridden
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "gain")
        .unwrap();
    assert!(gain.is_overridden);
    assert_eq!(gain.value, "50.000");

    // Reverting removes the delta and prunes the now-empty overrides table.
    state
        .revert_instance_property(&id, "TypedSample", "gain")
        .unwrap();
    let authored = state.nodes.iter().find(|n| n.id == id).unwrap();
    assert!(authored.overrides.is_none(), "delta pruned on revert");
    let reverted = state.snapshot();
    let gain = reverted
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "gain")
        .unwrap();
    assert!(!gain.is_overridden);
    assert_eq!(gain.value, "100.000");

    // Undo restores the override.
    state.undo();
    let restored = state.snapshot();
    let gain = restored
        .inspector_fields
        .iter()
        .find(|field| field.field_key == "gain")
        .unwrap();
    assert!(gain.is_overridden);
    assert_eq!(gain.value, "50.000");
}

#[test]
fn editing_instance_field_to_baseline_clears_the_override() {
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    let id = state.instantiate_node_asset(path, None).unwrap();

    state
        .set_selected_node_component_field("TypedSample", "gain", "50")
        .unwrap();
    assert!(
        state
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .overrides
            .is_some()
    );

    // Setting it back to the node_asset value auto-clears the delta.
    state
        .set_selected_node_component_field("TypedSample", "gain", "100")
        .unwrap();
    assert!(
        state
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .overrides
            .is_none()
    );
}

#[test]
fn revert_all_drops_every_override() {
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    let id = state.instantiate_node_asset(path, None).unwrap();

    state
        .set_selected_node_component_field("TypedSample", "gain", "50")
        .unwrap();
    state.revert_all_instance_overrides(&id).unwrap();
    assert!(
        state
            .nodes
            .iter()
            .find(|n| n.id == id)
            .unwrap()
            .overrides
            .is_none()
    );
}

#[test]
fn instance_override_writer_rejects_unversioned_existing_delta_without_mutation() {
    let path = "node_asset://typed";
    let mut state = EditorState::default();
    state.set_component_manifest(typed_component_manifest());
    state
        .node_asset_sources
        .insert(path.to_string(), typed_node_asset_file(100.0));
    attach_world_document(&mut state);
    let id = state.instantiate_node_asset(path, None).unwrap();
    state
        .nodes
        .iter_mut()
        .find(|node| node.id == id)
        .unwrap()
        .overrides = Some(acacia_binary::Table::from_iter([(
        "components".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    )]));

    let nodes_before = state.nodes.clone();
    let history_before = state.history.undo_stack.len();
    let error = state
        .set_selected_node_component_field("TypedSample", "gain", "50")
        .unwrap_err();

    assert!(matches!(
        error,
        EditorStateError::InvalidNodeInstanceOverrides {
            source: NodeError::MissingOverrideSchema,
            ..
        }
    ));
    assert_eq!(state.nodes, nodes_before);
    assert_eq!(state.history.undo_stack.len(), history_before);
    assert!(matches!(
        state.revert_all_instance_overrides(&id).unwrap_err(),
        EditorStateError::InvalidNodeInstanceOverrides {
            source: NodeError::MissingOverrideSchema,
            ..
        }
    ));
    assert_eq!(state.nodes, nodes_before);
    assert_eq!(state.history.undo_stack.len(), history_before);
    assert!(matches!(
        state.to_node_file().unwrap_err(),
        EditorStateError::InvalidNodeInstanceOverrides {
            source: NodeError::MissingOverrideSchema,
            ..
        }
    ));

    state.rebuild_expanded();
    assert!(
        state.expanded_nodes().is_empty(),
        "malformed instance data is rejected instead of exposed as an authored fallback"
    );
    assert!(state.console_entries.last().is_some_and(|entry| {
        entry
            .message
            .contains("instance override delta: version is missing")
    }));
}

#[test]
fn unresolved_instance_stays_as_failed_stub_and_reports_once_across_rebuilds() {
    let instance_id = Uuid::from_u128(0xF01).to_string();
    let source_path = "node_asset://missing";
    let mut state = EditorState::default();
    state.set_nodes(vec![instance_node(&instance_id, source_path, None)]);

    assert_eq!(state.expanded_nodes().len(), 1);
    assert_eq!(state.expanded_nodes()[0].id, instance_id);
    let reason = state
        .expansion
        .get(&instance_id)
        .and_then(|meta| meta.unexpanded_reason.clone())
        .expect("unresolved instance is marked as a failed stub");
    assert!(!reason.trim().is_empty());

    state.clear_console();
    for _ in 0..3 {
        state.rebuild_expanded();
    }

    let failures = state
        .console_entries
        .iter()
        .filter(|entry| {
            entry.level == ConsoleLevel::Error && entry.source.as_str() == "node-instance"
        })
        .collect::<Vec<_>>();
    assert_eq!(failures.len(), 1);
    assert!(failures[0].message.contains(&instance_id));
    assert!(failures[0].message.contains(&reason));

    state.nodes[0].instance = Some("node_asset://different-missing".to_string());
    state.rebuild_expanded();
    assert_eq!(
        state
            .console_entries
            .iter()
            .filter(|entry| {
                entry.level == ConsoleLevel::Error && entry.source.as_str() == "node-instance"
            })
            .count(),
        2,
        "a distinct resolution failure on the same node uses a different key"
    );
}
