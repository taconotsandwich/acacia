use super::*;

#[test]
fn create_2d_preset_under_2d_selection_parents_and_revalidates() {
    let mut state = dimension_preset_state();
    // Seed a 2D root and select it.
    let parent_id = Uuid::new_v4().to_string();
    state
        .set_nodes(vec![Node::new(parent_id.clone(), "Sprite Root")
            .with_transform_2d(TransformData2D::default())]);
    state.select_node(&parent_id);

    let child_id = state
        .create_node_with_preset("Camera 2D", &["Camera2D"], NodeDimension::D2)
        .expect("2D preset creates under a 2D parent");

    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert_eq!(child.parent_id.as_deref(), Some(parent_id.as_str()));
    assert!(
        child.transform_2d.is_some(),
        "2D preset must carry transform_2d"
    );
    assert_eq!(child.dimension(), NodeDimension::D2);
    // The engine loader accepts the resulting world.
    assert_world_loads_into_node_world(&state);
}

#[test]
fn create_2d_preset_under_3d_selection_falls_back_to_top_level() {
    let mut state = dimension_preset_state();
    let parent_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(parent_id.clone(), "Mesh Root")]);
    state.select_node(&parent_id);

    let child_id = state
        .create_node_with_preset("Camera 2D", &["Camera2D"], NodeDimension::D2)
        .expect("2D preset under a 3D parent falls back to top level");

    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert!(
        child.parent_id.is_none(),
        "a 2D node must not parent under a 3D selection"
    );
    assert_eq!(child.dimension(), NodeDimension::D2);
    assert_world_loads_into_node_world(&state);
}

#[test]
fn create_3d_preset_under_2d_selection_falls_back_to_top_level() {
    let mut state = dimension_preset_state();
    let parent_id = Uuid::new_v4().to_string();
    state
        .set_nodes(vec![Node::new(parent_id.clone(), "Sprite Root")
            .with_transform_2d(TransformData2D::default())]);
    state.select_node(&parent_id);

    let child_id = state
        .create_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
        .expect("3D preset under a 2D parent falls back to top level");

    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert!(
        child.parent_id.is_none(),
        "a 3D node must not parent under a 2D selection"
    );
    assert_eq!(child.dimension(), NodeDimension::D3);
    assert_world_loads_into_node_world(&state);
}

#[test]
fn create_under_2d_parent_requires_explicit_2d_with_mapped_transform() {
    let mut state = dimension_preset_state();
    let parent_id = Uuid::new_v4().to_string();
    state
        .set_nodes(vec![Node::new(parent_id.clone(), "Sprite Root")
            .with_transform_2d(TransformData2D::default())]);
    // Supply an explicit 3D transform: position (3,4,9), a quarter-turn about
    // +Z, scale (2,5,7). The 2D mapping drops z, takes x/y position and
    // scale, and reads the Z-angle from the quaternion.
    let angle = std::f32::consts::FRAC_PI_2;
    let (sin_half, cos_half) = (angle / 2.0).sin_cos();
    let child_id = state
        .create_node_with_options(
            Some("Child"),
            NewNodeParent::Under(&parent_id),
            Some((
                [3.0, 4.0, 9.0],
                [0.0, 0.0, sin_half, cos_half],
                [2.0, 5.0, 7.0],
            )),
            NodeDimension::D2,
        )
        .expect("explicit 2D create under a 2D parent succeeds");

    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert_eq!(child.parent_id.as_deref(), Some(parent_id.as_str()));
    let t2d = child
        .transform_2d
        .as_ref()
        .expect("inherited 2D node carries transform_2d");
    assert_eq!(t2d.position, [3.0, 4.0]);
    assert_eq!(t2d.scale, [2.0, 5.0]);
    assert!(
        (t2d.rotation - angle).abs() < 1.0e-4,
        "Z-angle should map to the 2D rotation, got {}",
        t2d.rotation
    );
    assert_world_loads_into_node_world(&state);
}

#[test]
fn create_at_top_level_requires_explicit_3d() {
    let mut state = dimension_preset_state();
    let node_id = state
        .create_node_with_options(
            Some("Solo"),
            NewNodeParent::SelectionOrTopLevel,
            None,
            NodeDimension::D3,
        )
        .expect("top-level create succeeds");
    let node = state
        .nodes
        .iter()
        .find(|node| node.id == node_id)
        .expect("created node exists");
    assert!(node.parent_id.is_none());
    assert_eq!(node.dimension(), NodeDimension::D3);
    assert!(node.transform_2d.is_none());
}

#[test]
fn reparent_across_dimensions_is_rejected_without_mutation() {
    let mut state = dimension_preset_state();
    let parent_3d = Uuid::new_v4().to_string();
    let child_2d = Uuid::new_v4().to_string();
    // A 2D root and a separate 3D root (multiple roots of different
    // dimensions are legal).
    state.set_nodes(vec![
        Node::new(parent_3d.clone(), "Mesh Root"),
        Node::new(child_2d.clone(), "Sprite Root").with_transform_2d(TransformData2D::default()),
    ]);
    let before = state.nodes.clone();
    let console_before = state.console_entries.len();

    let result = state.reparent_node(&child_2d, Some(&parent_3d));

    assert!(matches!(
        result,
        Err(EditorStateError::MixedDimensionReparent { ref child, .. }) if *child == child_2d
    ));
    // No mutation: world is byte-identical and nothing was pushed onto undo.
    assert_eq!(state.nodes, before);
    assert!(!state.snapshot().can_undo);
    // A console warning was emitted.
    assert!(
        state.console_entries.len() > console_before,
        "reparent rejection should log a console warning"
    );
    let last = state.console_entries.last().expect("console entry present");
    assert!(
        last.message.contains("2D")
            && last.message.contains("3D")
            && last.message.to_lowercase().contains("cannot reparent"),
        "warning should explain the dimension mismatch, got: {}",
        last.message
    );
}

#[test]
fn move_node_across_dimensions_is_rejected_without_mutation() {
    let mut state = dimension_preset_state();
    let parent_3d = Uuid::new_v4().to_string();
    let child_2d = Uuid::new_v4().to_string();
    // A 3D root and a separate 2D root (multiple roots of different
    // dimensions are legal). The hierarchy drag-drop path reaches
    // `move_node` directly, so it must reject a mixed-dimension drop too.
    state.set_nodes(vec![
        Node::new(parent_3d.clone(), "Mesh Root"),
        Node::new(child_2d.clone(), "Sprite Root").with_transform_2d(TransformData2D::default()),
    ]);
    let before = state.nodes.clone();
    let console_before = state.console_entries.len();

    // Drop the 2D node inside the 3D parent via the drag-drop entry point.
    let result = state.move_node(&child_2d, &parent_3d, DropPosition::Inside);

    assert!(matches!(
        result,
        Err(EditorStateError::MixedDimensionReparent { ref child, .. }) if *child == child_2d
    ));
    // No mutation: world is byte-identical and nothing was pushed onto undo.
    assert_eq!(state.nodes, before);
    assert!(!state.snapshot().can_undo);
    // A console warning was emitted explaining the mismatch.
    assert!(
        state.console_entries.len() > console_before,
        "move rejection should log a console warning"
    );
    let last = state.console_entries.last().expect("console entry present");
    assert!(
        last.message.contains("2D")
            && last.message.contains("3D")
            && last.message.to_lowercase().contains("cannot reparent"),
        "warning should explain the dimension mismatch, got: {}",
        last.message
    );
}

#[test]
fn move_node_within_same_dimension_still_succeeds() {
    let mut state = dimension_preset_state();
    let parent_3d = Uuid::new_v4().to_string();
    let other_3d = Uuid::new_v4().to_string();
    // Two 3D roots: dropping one inside the other is a same-dimension move
    // and must remain legal after the guard is added.
    state.set_nodes(vec![
        Node::new(parent_3d.clone(), "Mesh Root"),
        Node::new(other_3d.clone(), "Other Root"),
    ]);

    let result = state.move_node(&other_3d, &parent_3d, DropPosition::Inside);

    assert!(result.is_ok(), "same-dimension move should succeed");
    let moved = state
        .nodes
        .iter()
        .find(|node| node.id == other_3d)
        .expect("moved node exists");
    assert_eq!(moved.parent_id.as_deref(), Some(parent_3d.as_str()));
    assert!(state.snapshot().can_undo);
    assert_world_loads_into_node_world(&state);
}

/// A strict node file whose root carries `dimension = "general"` and no transform
/// table must load into the editor model as a [`NodeDimension::General`] node.
#[test]
fn general_node_parses_from_strict_file_into_the_model() {
    let toml_str = r#"
[node_file]
id = "11111111-1111-1111-1111-111111111111"
name = "logic"
format_version = 1

[[node]]
id = "22222222-2222-2222-2222-222222222222"
name = "GameManager"
dimension = "general"
"#;
    let node_file = acacia_node::parse_node_file(toml_str).expect("strict general file parses");
    let mut state = EditorState::default();
    state.load_world_document("assets/worlds/logic.acacia", node_file);

    let node = state
        .nodes
        .iter()
        .find(|node| node.name == "GameManager")
        .expect("general node loaded");
    assert_eq!(
        node.dimension(),
        NodeDimension::General,
        "the dimension key is authoritative, not inferred from transforms"
    );
    assert!(
        node.transform_2d.is_none(),
        "a general node carries no transform_2d"
    );
}

/// The strict v1 `dimension` key is authoritative in the editor model.
#[test]
fn strict_dimension_key_is_authoritative_in_editor_model() {
    let node = NodeData {
        id: Uuid::new_v4(),
        name: "General".to_string(),
        order: 0,
        parent: None,
        dimension: Some("general".to_string()),
        transform_3d: None,
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    };
    let node = Node::from_node_data(node, 1);
    assert_eq!(
        node.dimension(),
        NodeDimension::General,
        "the strict v1 dimension key is authoritative"
    );
}

/// Missing `dimension` is malformed strict v1 data, not something the editor
/// infers from transform tables.
#[test]
fn missing_dimension_node_data_is_rejected() {
    let node = NodeData {
        id: Uuid::new_v4(),
        name: "Malformed".to_string(),
        order: 0,
        parent: None,
        dimension: None,
        transform_3d: Some(TransformData3D::default()),
        transform_2d: None,
        components: acacia_binary::Table::new(),
        scripts: acacia_binary::Table::new(),
        refs: Default::default(),
        instance: None,
        overrides: None,
    };
    let result = std::panic::catch_unwind(|| Node::from_node_data(node, 1));
    assert!(result.is_err(), "missing dimension must fail loudly");
}

/// The shared structural guard rejects a dimensional child under a general
/// parent through `reparent_node`, and accepts a general child under any
/// parent. Exercises the general-specific rule directions.
#[test]
fn reparent_general_edge_rules_through_shared_guard() {
    let mut state = dimension_preset_state();
    let general_parent = Uuid::new_v4().to_string();
    let mesh_3d = Uuid::new_v4().to_string();
    let logic_child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new_with_dimension(general_parent.clone(), "Manager", NodeDimension::General),
        Node::new(mesh_3d.clone(), "Mesh Root"),
        Node::new_with_dimension(logic_child.clone(), "Logic", NodeDimension::General),
    ]);

    // A 3D node under a general parent is rejected (a general parent accepts
    // only general children).
    let rejected = state.reparent_node(&mesh_3d, Some(&general_parent));
    assert!(matches!(
        rejected,
        Err(EditorStateError::MixedDimensionReparent { ref child, .. }) if *child == mesh_3d
    ));
    let warn = state.console_entries.last().expect("console warning");
    assert!(
        warn.message.contains("3D") && warn.message.contains("General"),
        "warning names both kinds, got: {}",
        warn.message
    );

    // A general node hangs off a 3D parent (general child under any parent).
    state
        .reparent_node(&logic_child, Some(&mesh_3d))
        .expect("general child attaches under a 3D parent");
    let moved = state
        .nodes
        .iter()
        .find(|node| node.id == logic_child)
        .expect("moved general node exists");
    assert_eq!(moved.parent_id.as_deref(), Some(mesh_3d.as_str()));
    assert_eq!(moved.dimension(), NodeDimension::General);
}

/// The same general edge rules apply to the drag-drop `move_node` path.
#[test]
fn move_node_general_edge_rules_through_shared_guard() {
    let mut state = dimension_preset_state();
    let general_parent = Uuid::new_v4().to_string();
    let sprite_2d = Uuid::new_v4().to_string();
    let logic_child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new_with_dimension(general_parent.clone(), "Manager", NodeDimension::General),
        Node::new(sprite_2d.clone(), "Sprite Root").with_transform_2d(TransformData2D::default()),
        Node::new_with_dimension(logic_child.clone(), "Logic", NodeDimension::General),
    ]);

    // A 2D node dropped inside a general parent is rejected.
    let rejected = state.move_node(&sprite_2d, &general_parent, DropPosition::Inside);
    assert!(matches!(
        rejected,
        Err(EditorStateError::MixedDimensionReparent { ref child, .. }) if *child == sprite_2d
    ));

    // A general node dropped inside a 2D parent is allowed.
    state
        .move_node(&logic_child, &sprite_2d, DropPosition::Inside)
        .expect("general child drops under a 2D parent");
    let moved = state
        .nodes
        .iter()
        .find(|node| node.id == logic_child)
        .expect("moved general node exists");
    assert_eq!(moved.parent_id.as_deref(), Some(sprite_2d.as_str()));
    assert_eq!(moved.dimension(), NodeDimension::General);
}

/// Creating a dimensional node (a 3D camera preset) while a general node is
/// selected must not parent it under the general node — the shared guard
/// re-routes it to top level, keeping the dimensional node out of the general
/// subtree.
#[test]
fn create_dimensional_preset_under_general_falls_back_to_top_level() {
    let mut state = dimension_preset_state();
    let general_parent = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new_with_dimension(
        general_parent.clone(),
        "Manager",
        NodeDimension::General,
    )]);
    state.select_node(&general_parent);

    let child_id = state
        .create_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
        .expect("3D preset under a general selection falls back to top level");
    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert!(
        child.parent_id.is_none(),
        "a 3D node must not parent under a general selection"
    );
    assert_eq!(child.dimension(), NodeDimension::D3);
}

/// A general preset hangs off any selection: creating a general node while a
/// 3D node is selected parents it there (general child under any parent).
#[test]
fn create_general_preset_under_3d_parents_there() {
    let mut state = dimension_preset_state();
    let mesh_3d = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(mesh_3d.clone(), "Mesh Root")]);
    state.select_node(&mesh_3d);

    let child_id = state
        .create_node_with_preset("Manager", &[], NodeDimension::General)
        .expect("general preset attaches under any selection");
    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert_eq!(child.parent_id.as_deref(), Some(mesh_3d.as_str()));
    assert_eq!(child.dimension(), NodeDimension::General);
    assert!(
        child.transform_2d.is_none(),
        "a general node carries no transform_2d"
    );
}

/// An explicit general create under a general parent produces a general node
/// with no transform.
#[test]
fn create_under_general_requires_explicit_general() {
    let mut state = dimension_preset_state();
    let general_parent = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new_with_dimension(
        general_parent.clone(),
        "Manager",
        NodeDimension::General,
    )]);

    let child_id = state
        .create_node_with_options(
            Some("Child"),
            NewNodeParent::Under(&general_parent),
            None,
            NodeDimension::General,
        )
        .expect("explicit general create under a general parent succeeds");
    let child = state
        .nodes
        .iter()
        .find(|node| node.id == child_id)
        .expect("created child exists");
    assert_eq!(child.parent_id.as_deref(), Some(general_parent.as_str()));
    assert_eq!(child.dimension(), NodeDimension::General);
    assert!(child.transform_2d.is_none());
}

/// Duplicating a general subtree keeps every duplicated node general.
#[test]
fn duplicate_general_subtree_stays_general() {
    let mut state = dimension_preset_state();
    let root = Uuid::new_v4().to_string();
    let child = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new_with_dimension(root.clone(), "Manager", NodeDimension::General),
        Node::new_with_dimension(child.clone(), "SubLogic", NodeDimension::General)
            .with_parent_id(Some(root.clone())),
    ]);
    state.select_node(&root);

    state.duplicate_selected_node();

    // Original two + duplicated two = four, all general.
    assert_eq!(state.nodes.len(), 4);
    assert!(
        state
            .nodes
            .iter()
            .all(|node| node.dimension() == NodeDimension::General),
        "every node in a duplicated general subtree stays general"
    );
}

/// The editor saves a general node carrying `dimension =
/// "general"` and no transform key, and the engine loader accepts the
/// resulting file (round-trip proof).
#[test]
fn general_node_saves_without_transform_and_engine_loads_it() {
    use acacia_app::App;
    use acacia_node::{load_node_file_into_world_with_sources, NodePlugin};

    let mut state = EditorState::default();
    state.new_world_with_root("assets/worlds/logic.acacia", NodeDimension::General);

    let node_file = state.to_node_file().expect("general world serializes");
    assert_eq!(
        node_file.header.format_version, 1,
        "a general node saves as strict v1"
    );
    let root = &node_file.nodes[0];
    assert_eq!(root.dimension.as_deref(), Some("general"));
    assert!(
        root.transform_3d.is_none() && root.transform_2d.is_none(),
        "a general node emits no transform table"
    );

    let mut app = App::new();
    app.add_plugin(NodePlugin);
    load_node_file_into_world_with_sources(&mut app.world, &node_file)
        .expect("engine loads the editor's general node file");
}

/// Undo and redo of a reparent preserve every node's kind: a general child
/// reparented under a 3D node and undone/redone stays general throughout.
#[test]
fn undo_redo_reparent_preserves_dimensions() {
    let mut state = dimension_preset_state();
    let mesh_3d = Uuid::new_v4().to_string();
    let logic = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new(mesh_3d.clone(), "Mesh Root"),
        Node::new_with_dimension(logic.clone(), "Logic", NodeDimension::General),
    ]);

    state
        .reparent_node(&logic, Some(&mesh_3d))
        .expect("general child reparents under a 3D node");
    let kind_of = |state: &EditorState, id: &str| {
        state
            .nodes
            .iter()
            .find(|node| node.id == id)
            .map(Node::dimension)
            .expect("node exists")
    };
    assert_eq!(kind_of(&state, &logic), NodeDimension::General);
    assert_eq!(kind_of(&state, &mesh_3d), NodeDimension::D3);

    state.undo();
    assert_eq!(kind_of(&state, &logic), NodeDimension::General);
    assert_eq!(kind_of(&state, &mesh_3d), NodeDimension::D3);
    assert!(state
        .nodes
        .iter()
        .find(|node| node.id == logic)
        .expect("logic node exists")
        .parent_id
        .is_none());

    state.redo();
    assert_eq!(kind_of(&state, &logic), NodeDimension::General);
    assert_eq!(
        state
            .nodes
            .iter()
            .find(|node| node.id == logic)
            .expect("logic node exists")
            .parent_id
            .as_deref(),
        Some(mesh_3d.as_str())
    );
}
