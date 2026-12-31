use super::*;

#[test]
fn transform_edit_updates_selected_node_and_supports_undo() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);

    state.set_selected_node_transform_field("position", "1, 2, 3").unwrap();
    let edited_snapshot = state.snapshot();

    assert_eq!(edited_snapshot.selected_node_position, "1, 2, 3");
    assert_eq!(edited_snapshot.inspector_fields[3].value, "1.000, 2.000, 3.000");

    state.undo();

    assert_eq!(state.snapshot().selected_node_position, "0, 0, 0");
}

#[test]
fn transform_preview_commits_as_single_undo_step() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);
    let pre_drag_undo_label = state.snapshot().undo_label;

    state
        .set_node_transform_preview(&node_id, [1.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])
        .unwrap();
    state
        .set_node_transform_preview(&node_id, [2.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])
        .unwrap();

    assert_eq!(state.snapshot().selected_node_position, "2, 0, 0");
    assert_eq!(
        state.snapshot().undo_label,
        pre_drag_undo_label,
        "preview moves must not push undo commands"
    );

    state
        .commit_node_transform(&node_id, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])
        .unwrap();
    assert_eq!(state.snapshot().undo_label, "Edit Player transform");

    state.undo();

    assert_eq!(state.snapshot().selected_node_position, "0, 0, 0");
    assert_eq!(state.snapshot().undo_label, pre_drag_undo_label);
}

const NO_ROTATION: [f32; 4] = [0.0, 0.0, 0.0, 1.0];
const NO_SCALE: [f32; 3] = [1.0, 1.0, 1.0];

/// A world of three plain nodes, with their ids.
fn plain_world() -> (EditorState, Vec<String>) {
    let ids: Vec<String> = (0..3).map(|_| Uuid::new_v4().to_string()).collect();
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    state.set_nodes(
        ids.iter()
            .enumerate()
            .map(|(index, id)| Node::new(id.clone(), format!("Node {index}")))
            .collect(),
    );
    (state, ids)
}

#[test]
fn a_world_with_no_instance_shows_its_authored_nodes_without_a_copy() {
    let (mut state, ids) = plain_world();
    assert!(std::ptr::eq(&*state.nodes, &*state.expanded_nodes));
    let loaded = state.expanded_nodes.revision();

    state
        .set_node_transform_preview(&ids[1], [1.0, 2.0, 3.0], NO_ROTATION, NO_SCALE)
        .unwrap();

    assert!(std::ptr::eq(&*state.nodes, &*state.expanded_nodes));
    assert_ne!(state.expanded_nodes.revision(), loaded);
    assert_ne!(state.expanded_nodes.revision(), state.nodes.revision());
}

#[test]
fn a_preview_of_one_node_shows_every_node_as_a_rebuild_from_the_authored_ones_does() {
    let (mut state, ids) = plain_world();
    let before = state.expanded_nodes().to_vec();

    state
        .set_node_transform_preview(&ids[1], [1.0, 2.0, 3.0], NO_ROTATION, NO_SCALE)
        .unwrap();

    let mut rebuilt = EditorState::default();
    attach_world_document(&mut rebuilt);
    rebuilt.set_nodes(state.nodes.iter().map(|node| (**node).clone()).collect());
    assert_eq!(state.expanded_nodes(), rebuilt.expanded_nodes());
    assert_eq!(state.expanded_nodes()[1].position, [1.0, 2.0, 3.0]);
    assert_eq!(state.expanded_nodes()[0], before[0]);
    assert_eq!(state.expanded_nodes()[2], before[2]);
}

/// The snapshot without its console, which every undo and redo adds a line to.
fn without_console(mut snapshot: EditorPanelSnapshot) -> EditorPanelSnapshot {
    snapshot.console_entries = Default::default();
    snapshot.console_first_sequence = 0;
    snapshot
}

#[test]
fn undo_and_redo_after_a_preview_show_what_they_showed_before_it() {
    let (mut state, ids) = plain_world();
    state.select_node(&ids[0]);
    state
        .set_node_transform(&ids[0], [1.0, 0.0, 0.0], NO_ROTATION, NO_SCALE)
        .unwrap();
    state.undo();
    let undone = without_console(state.snapshot());
    state.redo();
    let redone = without_console(state.snapshot());
    assert_ne!(undone.nodes, redone.nodes);

    state
        .set_node_transform_preview(&ids[2], [5.0, 5.0, 5.0], NO_ROTATION, NO_SCALE)
        .unwrap();
    assert_ne!(state.snapshot().nodes, redone.nodes);
    state.undo();
    assert_eq!(without_console(state.snapshot()), undone);
    state.redo();
    assert_eq!(without_console(state.snapshot()), redone);
}

#[test]
fn transform_preview_commits_2d_node_as_transform2d() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![
        Node::new_with_dimension(node_id.clone(), "Player", NodeDimension::D2)
            .with_transform_2d(TransformData2D::default()),
    ]);
    state.select_node(&node_id);
    let pre_drag_undo_label = state.snapshot().undo_label;

    state
        .set_node_transform_preview(&node_id, [4.0, 5.0, 99.0], [0.0, 0.0, 0.0, 1.0], [2.0, 3.0, 7.0])
        .unwrap();

    let edited = state.nodes[0].transform_2d.clone().expect("2D transform");
    assert_eq!(edited.position, [4.0, 5.0]);
    assert_eq!(edited.rotation, 0.0);
    assert_eq!(edited.scale, [2.0, 3.0]);
    assert_eq!(
        state.snapshot().undo_label,
        pre_drag_undo_label,
        "2D preview moves must not push undo commands"
    );

    state
        .commit_node_transform(&node_id, [0.0, 0.0, 0.0], [0.0, 0.0, 0.0, 1.0], [1.0, 1.0, 1.0])
        .unwrap();
    assert_eq!(state.snapshot().undo_label, "Edit Player transform");

    state.undo();

    let reverted = state.nodes[0].transform_2d.clone().expect("2D transform");
    assert_eq!(reverted, TransformData2D::default());
    assert_eq!(state.snapshot().undo_label, pre_drag_undo_label);
}

#[test]
fn transform_edit_rejects_invalid_input_without_mutating() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);

    let result = state.set_selected_node_transform_field("scale", "1, nope, 3");

    assert!(matches!(result, Err(EditorStateError::InvalidTransformInput { .. })));
    assert_eq!(state.snapshot().selected_node_scale, "1, 1, 1");
}

#[test]
fn atomic_inspector_flush_preserves_all_pending_fields() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.select_node(&node_id);

    state
        .flush_selected_node_inspector("Actor", "0.0001, 0.0002, 0.0003", "0, 0, 90", "2, 2, 2")
        .unwrap();
    let node_file = state.to_node_file().unwrap();

    assert_eq!(state.snapshot().selected_node_name, "Actor");
    assert_eq!(state.snapshot().selected_node_position, "0.0001, 0.0002, 0.0003");
    // The rotation param is Euler degrees; the headless readout reports the
    // stored quaternion (see inspector_state.rs), here a 90-degree Z turn.
    let transform_3d = node_file.nodes[0].transform_3d.as_ref().unwrap();
    assert_eq!(transform_3d.position, [0.0001, 0.0002, 0.0003]);
    let [rx, ry, rz, rw] = transform_3d.rotation;
    assert!((rx - 0.0).abs() < 1.0e-6);
    assert!((ry - 0.0).abs() < 1.0e-6);
    assert!((rz - std::f32::consts::FRAC_1_SQRT_2).abs() < 1.0e-5);
    assert!((rw - std::f32::consts::FRAC_1_SQRT_2).abs() < 1.0e-5);
}

#[test]
fn attach_script_to_selected_node_is_undoable_and_persistent() {
    let mut state = EditorState::default();
    attach_world_document(&mut state);
    let node_id = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(node_id.clone(), "Player")]);
    state.set_script_behavior_manifest(vec![script_behavior("SampleProject.Scripts.PlayerController")], None);
    state.select_node(&node_id);

    state
        .attach_script_to_selected_node("SampleProject.Scripts.PlayerController")
        .unwrap();
    let node_file = state.to_node_file().unwrap();

    assert!(
        node_file.nodes[0]
            .scripts
            .contains_key("SampleProject.Scripts.PlayerController")
    );
    // An attached script with no serialized fields still renders one
    // read-only row grouped under the script name.
    assert!(state.snapshot().inspector_fields.iter().any(|field| {
        field.group == "SampleProject.Scripts.PlayerController"
            && field.name == "Script"
            && field.value == "SampleProject.Scripts.PlayerController"
            && field.is_script
            && !field.editable
    }));

    state.undo();

    assert!(
        !state.to_node_file().unwrap().nodes[0]
            .scripts
            .contains_key("SampleProject.Scripts.PlayerController")
    );
}
