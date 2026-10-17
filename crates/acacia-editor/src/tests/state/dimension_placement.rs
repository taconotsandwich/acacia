use super::*;

/// A world of `General "Level" > 2D "Canvas" > 2D "Sprite"` and
/// `3D "Mesh Root" > 3D "Mesh"`, with the given node selected.
fn placement_state(selected: &str) -> (EditorState, [String; 5]) {
    let mut state = dimension_preset_state();
    let ids: [String; 5] = std::array::from_fn(|_| Uuid::new_v4().to_string());
    let [level, canvas, sprite, mesh_root, mesh] = ids.clone();
    state.set_nodes(vec![
        Node::new_with_dimension(level.clone(), "Level", NodeDimension::General),
        Node::new(canvas.clone(), "Canvas")
            .with_parent_id(Some(level))
            .with_transform_2d(TransformData2D::default()),
        Node::new(sprite, "Sprite")
            .with_parent_id(Some(canvas))
            .with_transform_2d(TransformData2D::default()),
        Node::new(mesh_root.clone(), "Mesh Root"),
        Node::new(mesh, "Mesh").with_parent_id(Some(mesh_root)),
    ]);
    let names = ["Level", "Canvas", "Sprite", "Mesh Root", "Mesh"];
    let index = names
        .iter()
        .position(|name| *name == selected)
        .expect("a fixture node name");
    let selected_id = ids[index].clone();
    state.select_node(&selected_id);
    (state, ids)
}

fn parent_of(state: &EditorState, id: &str) -> Option<String> {
    state
        .nodes
        .iter()
        .find(|node| node.id == id)
        .expect("created node exists")
        .parent_id
        .clone()
}

fn has_note(state: &EditorState, parts: &[&str]) -> bool {
    state
        .console_entries
        .iter()
        .any(|entry| parts.iter().all(|part| entry.message.contains(part)))
}

/// A 3D preset created while a 2D node is selected lands under the nearest
/// general ancestor, skipping the 2D ancestors that cannot parent it, and is
/// selected.
#[test]
fn create_3d_preset_under_a_2d_selection_lands_under_the_nearest_general_ancestor() {
    let (mut state, [level, ..]) = placement_state("Sprite");

    let id = state
        .create_node_with_preset("Camera", &["Camera3D"], NodeDimension::D3)
        .expect("3D preset is placed");

    assert_eq!(parent_of(&state, &id).as_deref(), Some(level.as_str()));
    assert_eq!(state.selected_node_id, id);
    assert!(
        has_note(&state, &["under 'Level'", "selected 2D node 'Sprite'"]),
        "a note names the ancestor and the selection, got: {:?}",
        state.console_entries
    );
    assert_world_loads_into_node_world(&state);
}

/// A bare create of another kind than the selection takes the same route.
#[test]
fn create_node_of_another_kind_lands_under_the_nearest_general_ancestor() {
    let (mut state, [level, ..]) = placement_state("Canvas");

    let id = state
        .create_node_with_options(
            Some("Probe"),
            NewNodeParent::SelectionOrTopLevel,
            None,
            NodeDimension::D3,
        )
        .expect("3D create under a 2D selection is placed");

    assert_eq!(parent_of(&state, &id).as_deref(), Some(level.as_str()));
    assert_eq!(state.selected_node_id, id);
    assert_world_loads_into_node_world(&state);
}

/// With no general ancestor, a node of another kind lands at the top level and
/// is selected.
#[test]
fn create_node_of_another_kind_without_a_general_ancestor_lands_at_top_level() {
    let (mut state, _) = placement_state("Mesh");

    let id = state
        .create_node_with_options(
            Some("Overlay"),
            NewNodeParent::SelectionOrTopLevel,
            None,
            NodeDimension::D2,
        )
        .expect("2D create under a 3D selection is placed");

    assert_eq!(parent_of(&state, &id), None);
    assert_eq!(state.selected_node_id, id);
    assert!(
        has_note(&state, &["at top level", "selected 3D node 'Mesh'"]),
        "a note says top level and names the selection, got: {:?}",
        state.console_entries
    );
    assert_world_loads_into_node_world(&state);
}

/// A selection of the same kind, or a general selection, parents the new node
/// directly.
#[test]
fn create_node_parents_under_a_selection_that_accepts_its_kind() {
    for (selected, dimension) in [
        ("Level", NodeDimension::D2),
        ("Level", NodeDimension::D3),
        ("Level", NodeDimension::General),
        ("Sprite", NodeDimension::D2),
        ("Mesh", NodeDimension::General),
    ] {
        let (mut state, _) = placement_state(selected);
        let selected_id = state.selected_node_id.clone();

        let id = state
            .create_node_with_options(
                Some("Child"),
                NewNodeParent::SelectionOrTopLevel,
                None,
                dimension,
            )
            .unwrap_or_else(|err| panic!("{dimension:?} under {selected}: {err}"));

        assert_eq!(
            parent_of(&state, &id).as_deref(),
            Some(selected_id.as_str()),
            "{dimension:?} under {selected}"
        );
        assert_eq!(state.selected_node_id, id);
    }
}

/// An explicit parent that cannot hold the kind stays a clean error: only the
/// selection-aware create looks for another parent.
#[test]
fn explicit_parent_of_another_kind_is_still_rejected() {
    let (mut state, [_, _, sprite, ..]) = placement_state("Sprite");
    let before = state.nodes.len();

    let result = state.create_node_with_options(
        Some("Probe"),
        NewNodeParent::Under(&sprite),
        None,
        NodeDimension::D3,
    );

    assert!(
        matches!(result, Err(EditorStateError::MixedDimensionCreate { .. })),
        "got {result:?}"
    );
    assert_eq!(state.nodes.len(), before);
}
