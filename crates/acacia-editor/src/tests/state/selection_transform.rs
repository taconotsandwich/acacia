use super::*;

#[test]
fn set_section_enabled_on_node_is_undoable_and_hidden_from_fields() {
    let (mut state, node_id) = world_with_script_behaviors(&["Game.SampleBehaviour"]);
    state
        .attach_script_to_node(&node_id, "Game.SampleBehaviour")
        .unwrap();

    state
        .set_section_enabled_on_node(&node_id, "script:Game.SampleBehaviour", false)
        .unwrap();

    let node_file = state.to_node_file().unwrap();
    let script = node_file.nodes[0].scripts["Game.SampleBehaviour"]
        .as_table()
        .expect("script table");
    assert!(!component_table_enabled(script));
    assert!(script.contains_key(COMPONENT_METADATA_TABLE));

    let snapshot = state.snapshot();
    let section = snapshot
        .inspector_sections
        .iter()
        .find(|section| section.component == "Game.SampleBehaviour")
        .expect("script section");
    assert!(!section.enabled);
    assert!(!snapshot.inspector_fields.iter().any(|field| {
        field.group == "Game.SampleBehaviour" && field.name == COMPONENT_METADATA_TABLE
    }));

    state.undo();

    let node_file = state.to_node_file().unwrap();
    let script = node_file.nodes[0].scripts["Game.SampleBehaviour"]
        .as_table()
        .expect("script table");
    assert!(component_table_enabled(script));
    assert!(!script.contains_key(COMPONENT_METADATA_TABLE));
}

#[test]
fn attach_script_to_missing_node_is_rejected() {
    let (mut state, _node_id) = world_with_script_behaviors(&["Game.SampleBehaviour"]);

    let result = state.attach_script_to_node("does-not-exist", "Game.SampleBehaviour");
    assert!(matches!(result, Err(EditorStateError::InvalidNodeId(_))));
}

#[test]
fn detach_script_rejects_unattached_script() {
    let (mut state, node_id) = world_with_script_behaviors(&["Game.SampleBehaviour"]);

    let result = state.detach_script_from_node(&node_id, "Ghost");
    assert!(matches!(
        result,
        Err(EditorStateError::UnknownScript { script }) if script == "Ghost"
    ));
}

#[test]
fn attachable_scripts_lists_unattached_compiled_behaviors() {
    let (mut state, node_id) = world_with_script_behaviors(&["Game.Alpha", "Game.Beta"]);

    assert_eq!(
        state.attachable_scripts(&node_id),
        vec!["Game.Alpha".to_string(), "Game.Beta".to_string()]
    );

    state.attach_script_to_node(&node_id, "Game.Alpha").unwrap();
    assert_eq!(
        state.attachable_scripts(&node_id),
        vec!["Game.Beta".to_string()]
    );
}

#[test]
fn node_selection_updates_selection_inspector_and_console() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Camera").with_inspector_fields(
        vec![InspectorField::new("Transform3D", "Position", "0, 1, 2")],
    )]);

    state.select_node("node-1");
    let snapshot = state.snapshot();

    assert_eq!(snapshot.selected_node_id, "node-1");
    assert!(snapshot.selected_asset_id.is_empty());
    assert_eq!(snapshot.inspector_fields[0].name, "Position");
    assert_eq!(snapshot.viewport_status, "Selected node: Camera");
    assert_eq!(snapshot.console_entries.len(), 1);
    assert!(snapshot.can_undo);
    assert_eq!(snapshot.undo_label, "Select node Camera");
}

#[test]
fn asset_selection_populates_inspector_sections_from_asset_fields() {
    let mut state = EditorState::default();
    state.set_assets(vec![
        AssetEntry::new("asset-1", "hero.png", "Texture2D", "textures/hero.png")
            .with_inspector_fields(vec![
                InspectorField::new("Asset", "Id", "asset-1"),
                InspectorField::new("Asset", "Kind", "Texture2D"),
                InspectorField::new("Import", "State", "Imported"),
            ]),
    ]);

    state.select_asset("asset-1");
    let snapshot = state.snapshot();

    assert!(snapshot.selected_node_id.is_empty());
    assert_eq!(snapshot.selected_asset_id, "asset-1");
    assert_eq!(
        snapshot
            .inspector_sections
            .iter()
            .map(|section| section.title.as_str())
            .collect::<Vec<_>>(),
        vec!["Asset", "Import"]
    );
    assert_eq!(snapshot.inspector_sections[0].fields.len(), 2);
    assert_eq!(snapshot.inspector_sections[1].fields[0].name, "State");
}

#[test]
fn intrinsic_transform_rows_are_editable_with_field_keys() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Player")]);
    state.select_node("node-1");
    let fields = state.snapshot().inspector_fields;

    // The three Transform rows opt in to inline editing with stable keys.
    for (name, key) in [
        ("Position", "position"),
        ("Rotation", "rotation"),
        ("Scale", "scale"),
    ] {
        let row = fields
            .iter()
            .find(|field| field.group == "Transform3D" && field.name == name)
            .unwrap_or_else(|| panic!("missing Transform/{name} row"));
        assert!(row.editable, "Transform/{name} should be editable");
        assert_eq!(row.field_key, key);
    }

    // Intrinsic Node rows stay read-only with no key.
    for row in fields.iter().filter(|field| field.group == "Node") {
        assert!(!row.editable, "Node/{} should stay read-only", row.name);
        assert!(row.field_key.is_empty());
    }
}

/// The 3D Rotation row is stored as a quaternion but edited as Euler degrees:
/// the raw field carries the "euler" kind (not the generic "vec3"/"quat") and
/// a zero rotation displays as "0.000, 0.000, 0.000", not the identity quat.
#[test]
fn rotation_row_displays_euler_degrees_not_raw_quaternion() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Player")]);
    state.select_node("node-1");
    let fields = state.snapshot().inspector_fields;

    let rotation = fields
        .iter()
        .find(|field| field.group == "Transform3D" && field.name == "Rotation")
        .expect("missing Transform/Rotation row");
    assert_eq!(rotation.editor_kind, "euler");
    assert_eq!(rotation.value, "0.000, 0.000, 0.000");
}

/// Editing the Rotation row with a 90-degree yaw commits a quaternion turn
/// about Z and round-trips back to the same Euler triple, proving degrees is
/// the UI unit while storage stays a quaternion.
#[test]
fn rotation_row_edit_round_trips_through_quaternion_storage() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);

    state
        .set_selected_node_transform_field("rotation", "0, 0, 90")
        .unwrap();

    let node = state.nodes.iter().find(|node| node.id == node_id).unwrap();
    assert!((node.rotation[0]).abs() < 1.0e-6);
    assert!((node.rotation[1]).abs() < 1.0e-6);
    assert!((node.rotation[2] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1.0e-5);
    assert!((node.rotation[3] - std::f32::consts::FRAC_1_SQRT_2).abs() < 1.0e-5);

    let rotation = state
        .snapshot()
        .inspector_fields
        .iter()
        .find(|field| field.group == "Transform3D" && field.name == "Rotation")
        .expect("missing Transform/Rotation row")
        .value
        .clone();
    assert_eq!(rotation, "0.000, 0.000, 90.000");
}

/// An invalid Rotation edit (wrong channel count) is rejected without
/// mutating the node, mirroring the Position/Scale validation behavior.
#[test]
fn rotation_row_edit_rejects_invalid_input() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);

    let result = state.set_selected_node_transform_field("rotation", "0, nope, 90");

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidTransformInput { .. })
    ));
    let node = state.nodes.iter().find(|node| node.id == node_id).unwrap();
    assert_eq!(node.rotation, [0.0, 0.0, 0.0, 1.0]);
}

/// A 2D node presents a native 2D Transform section: `vec2` Position/Scale and
/// a scalar Rotation row, with values read from `transform_2d` (not the unused
/// 3D fields). The shared `position`/`rotation`/`scale` field keys route both
/// dimensions through the one transform write path.
#[test]
fn transform_section_for_2d_node_uses_native_2d_shape() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Sprite").with_transform_2d(
        TransformData2D {
            position: [3.0, 4.0],
            rotation: 1.5,
            scale: [2.0, 0.5],
        },
    )]);
    state.select_node("node-1");
    let fields = state.snapshot().inspector_fields;

    let row = |name: &str| {
        fields
            .iter()
            .find(|field| field.group == "Transform2D" && field.name == name)
            .unwrap_or_else(|| panic!("missing Transform/{name} row"))
            .clone()
    };

    let position = row("Position");
    assert_eq!(position.editor_kind, "vec2");
    assert_eq!(position.field_key, "position");
    assert!(position.editable);
    assert_eq!(position.value, "3.000, 4.000");

    let rotation = row("Rotation");
    assert_eq!(rotation.editor_kind, "text");
    assert_eq!(rotation.field_key, "rotation");
    assert_eq!(rotation.value, "1.500");

    let scale = row("Scale");
    assert_eq!(scale.editor_kind, "vec2");
    assert_eq!(scale.field_key, "scale");
    assert_eq!(scale.value, "2.000, 0.500");

    // The headless readout mirrors the native 2D values rather than the
    // identity 3D fields a 2D node leaves untouched.
    let snapshot = state.snapshot();
    assert_eq!(snapshot.selected_node_position, "3, 4");
    assert_eq!(snapshot.selected_node_rotation, "1.5");
    assert_eq!(snapshot.selected_node_scale, "2, 0.5");
}

/// Editing a 2D node's transform writes through `transform_2d` (the 3D fields
/// stay at identity), is undoable, and round-trips through the saved file as a
/// `transform_2d` table with no `transform_3d`.
#[test]
fn transform_edit_on_2d_node_writes_transform_2d_undoably() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(node_id.clone(), "Sprite").with_transform_2d(TransformData2D::default()),
    ]);
    state.select_node(&node_id);

    state
        .set_selected_node_transform_field("position", "5, 6")
        .unwrap();
    state
        .set_selected_node_transform_field("rotation", "0.75")
        .unwrap();

    let node = state.nodes.iter().find(|node| node.id == node_id).unwrap();
    let transform_2d = node
        .transform_2d
        .as_ref()
        .expect("2D node keeps a 2D transform");
    assert_eq!(transform_2d.position, [5.0, 6.0]);
    assert_eq!(transform_2d.rotation, 0.75);
    // The unused 3D fields never moved.
    assert_eq!(node.position, [0.0, 0.0, 0.0]);

    let node_file = state.to_node_file().unwrap();
    let saved = &node_file.nodes[0];
    assert!(saved.transform_3d.is_none());
    assert_eq!(saved.transform_2d.as_ref().unwrap().position, [5.0, 6.0]);
    assert_eq!(saved.dimension.as_deref(), Some("2d"));

    // Undo reverts the most recent (rotation) edit only.
    state.undo();
    let reverted = state.nodes.iter().find(|node| node.id == node_id).unwrap();
    assert_eq!(reverted.transform_2d.as_ref().unwrap().rotation, 0.0);
    assert_eq!(reverted.transform_2d.as_ref().unwrap().position, [5.0, 6.0]);
}

/// A bad 2D channel value is rejected without mutating the node, mirroring the
/// 3D path's validation behavior.
#[test]
fn transform_edit_on_2d_node_rejects_invalid_input() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(node_id.clone(), "Sprite").with_transform_2d(TransformData2D::default()),
    ]);
    state.select_node(&node_id);

    let result = state.set_selected_node_transform_field("position", "1, nope");

    assert!(matches!(
        result,
        Err(EditorStateError::InvalidTransformInput { .. })
    ));
    assert_eq!(state.snapshot().selected_node_position, "0, 0");
}

/// A general node has no transform of any kind, so the inspector exposes no
/// Transform rows and a stray transform edit is rejected (never materializes a
/// transform on a marked-general node).
#[test]
fn general_node_has_no_transform_section_and_rejects_edits() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new_with_dimension(
        node_id.clone(),
        "Logic",
        NodeDimension::General,
    )]);
    state.select_node(&node_id);

    let snapshot = state.snapshot();
    assert!(
        !snapshot
            .inspector_fields
            .iter()
            .any(|field| is_transform_group(&field.group)),
        "general node should expose no Transform rows"
    );
    assert_eq!(snapshot.selected_node_position, "");
    assert_eq!(snapshot.selected_node_rotation, "");
    assert_eq!(snapshot.selected_node_scale, "");

    let result = state.set_selected_node_transform_field("position", "1, 2, 3");
    assert!(matches!(
        result,
        Err(EditorStateError::InvalidTransformInput { .. })
    ));
}

#[test]
fn inactive_node_serializes_as_disabled_component() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(&node_id, "Actor")]);

    state.set_node_active(&node_id, false).unwrap();
    let node_file = state.to_node_file().unwrap();
    let components = &node_file.nodes[0].components;

    assert!(components.contains_key(DISABLED_COMPONENT_KEY));
}

#[test]
fn node_active_state_reads_canonical_disabled_marker_only() {
    let mut canonical_components = acacia_binary::Table::new();
    canonical_components.insert(
        DISABLED_COMPONENT_KEY.to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    assert!(!node_components_active(&canonical_components));

    let mut noncanonical_components = acacia_binary::Table::new();
    let mut editor = acacia_binary::Table::new();
    editor.insert("active".to_string(), acacia_binary::Value::Boolean(false));
    noncanonical_components.insert("__editor".to_string(), acacia_binary::Value::Table(editor));
    noncanonical_components.insert(
        "Disabled".to_string(),
        acacia_binary::Value::Table(acacia_binary::Table::new()),
    );
    assert!(node_components_active(&noncanonical_components));
}

#[test]
fn asset_selection_clears_node_selection() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Camera")]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "main.acacia",
        "acacia.node.nodeasset",
        "assets/worlds/main.acacia",
    )]);

    state.select_node("node-1");
    state.select_asset("asset-1");
    let snapshot = state.snapshot();

    assert_eq!(snapshot.selected_asset_id, "asset-1");
    assert!(snapshot.selected_node_id.is_empty());
    assert_eq!(snapshot.viewport_status, "Selected asset: main.acacia");
}

#[test]
fn tool_activation_changes_tool_and_can_clear_console() {
    let mut state = EditorState::default();

    state.activate_tool("move").unwrap();
    let snapshot = state.snapshot();

    assert_eq!(snapshot.active_tool, ToolId::from(BuiltinTool::Move));
    assert_eq!(snapshot.console_entries.len(), 1);

    state.clear_console();
    assert!(state.snapshot().console_entries.is_empty());
}

#[test]
fn selection_commands_support_undo_and_redo() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Camera")]);
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "main.acacia",
        "acacia.node.nodeasset",
        "assets/worlds/main.acacia",
    )]);

    state.select_node("node-1");
    state.select_asset("asset-1");
    state.undo();
    let undo_snapshot = state.snapshot();

    assert_eq!(undo_snapshot.selected_node_id, "node-1");
    assert!(undo_snapshot.selected_asset_id.is_empty());
    assert!(undo_snapshot.can_redo);
    assert_eq!(undo_snapshot.redo_label, "Select asset main.acacia");

    state.redo();
    let redo_snapshot = state.snapshot();

    assert_eq!(redo_snapshot.selected_asset_id, "asset-1");
    assert!(redo_snapshot.selected_node_id.is_empty());
}

#[test]
fn tool_commands_support_undo_and_redo() {
    let mut state = EditorState::default();

    state.activate_tool("move").unwrap();
    state.undo();

    assert_eq!(
        state.snapshot().active_tool,
        ToolId::from(BuiltinTool::Select)
    );

    state.redo();

    assert_eq!(
        state.snapshot().active_tool,
        ToolId::from(BuiltinTool::Move)
    );
}

#[test]
fn replacing_world_data_clears_history() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new("node-1", "Camera")]);
    state.select_node("node-1");

    state.set_nodes(vec![Node::new("node-2", "Light")]);
    let snapshot = state.snapshot();

    assert!(snapshot.selected_node_id.is_empty());
    assert!(!snapshot.can_undo);
    assert!(!snapshot.can_redo);
}

#[test]
fn replacing_asset_data_clears_history() {
    let mut state = EditorState::default();
    state.set_assets(vec![AssetEntry::new(
        "asset-1",
        "main.acacia",
        "acacia.node.nodeasset",
        "assets/worlds/main.acacia",
    )]);
    state.select_asset("asset-1");

    state.set_assets(vec![AssetEntry::new(
        "asset-2",
        "player.cs",
        "acacia.asset.script",
        "src/player.cs",
    )]);
    let snapshot = state.snapshot();

    assert!(snapshot.selected_asset_id.is_empty());
    assert!(!snapshot.can_undo);
    assert!(!snapshot.can_redo);
}
