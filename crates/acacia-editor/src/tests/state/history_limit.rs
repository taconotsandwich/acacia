use super::*;
use crate::EditorTransactionId;

fn world_with_nodes(count: usize) -> (EditorState, String) {
    let mut state = EditorState::default();
    let nodes: Vec<Node> = (0..count)
        .map(|index| Node::new(uuid::Uuid::new_v4().to_string(), format!("Node {index}")))
        .collect();
    let first = nodes[0].id.clone();
    state.set_nodes(nodes);
    (state, first)
}

fn step_bytes(state: &EditorState) -> usize {
    state.history.undo_stack.last().unwrap().command.held_bytes()
}

fn labels(state: &EditorState) -> Vec<&str> {
    state.history.undo_stack.iter().map(|step| step.label()).collect()
}

#[test]
fn the_oldest_steps_go_once_the_history_holds_more_than_its_limit() {
    let (mut state, node) = world_with_nodes(3);
    state.rename_node(&node, "Edit 0").unwrap();
    state.history.limit = 3 * step_bytes(&state);
    for edit in 1..=6 {
        state.rename_node(&node, &format!("Edit {edit}")).unwrap();
    }
    assert_eq!(state.history.undo_stack.len(), 3);

    for _ in 0..3 {
        assert!(state.undo().is_some());
    }
    assert!(!state.can_undo());
    assert_eq!(state.nodes[0].name, "Edit 3");
    for _ in 0..3 {
        assert!(state.redo().is_some());
    }
    assert_eq!(state.nodes[0].name, "Edit 6");
}

#[test]
fn the_newest_step_stays_however_much_it_holds() {
    let (mut state, node) = world_with_nodes(1);
    state.history.limit = 1;
    state.rename_node(&node, "First").unwrap();
    state.rename_node(&node, "Second").unwrap();

    assert_eq!(state.history.undo_stack.len(), 1);
    state.undo().unwrap();
    assert_eq!(state.nodes[0].name, "First");
}

/// The saved state is told by its contents. With the step that led away from
/// it gone, undo cannot reach it, and the document stays unsaved.
#[test]
fn dropping_steps_leaves_the_saved_state_right() {
    let (mut state, node) = world_with_nodes(1);
    state.mark_world_saved();
    assert!(!state.has_unsaved_world_changes());
    state.history.limit = 1;
    state.rename_node(&node, "First").unwrap();
    state.rename_node(&node, "Second").unwrap();
    assert!(state.has_unsaved_world_changes());

    state.undo().unwrap();
    assert!(!state.can_undo());
    assert!(state.has_unsaved_world_changes(), "undo stopped before the saved state");

    state.mark_world_saved();
    assert!(!state.has_unsaved_world_changes());
    state.redo().unwrap();
    assert!(state.has_unsaved_world_changes());
    state.undo().unwrap();
    assert!(!state.has_unsaved_world_changes());
}

/// Nodes an edit left alone are shared with the live world, so in a large
/// world one renamed node costs its own size and a pointer for each other.
#[test]
fn an_edit_counts_the_nodes_it_changed_and_not_the_ones_it_shares() {
    let (mut small, node) = world_with_nodes(1);
    small.rename_node(&node, "Renamed").unwrap();
    let (mut large, node) = world_with_nodes(1001);
    large.rename_node(&node, "Renamed").unwrap();

    let pointers = 1000 * size_of::<Arc<Node>>();
    let own = step_bytes(&small);
    assert!((own..own + pointers + 64).contains(&step_bytes(&large)));
}

#[test]
fn an_asset_edit_counts_one_copy_of_the_list_with_its_texts() {
    let mut state = EditorState::default();
    let rows = |label: &str| -> Vec<AssetEntry> {
        (0..100)
            .map(|index| {
                AssetEntry::new(format!("{index}"), "row", "acacia.data.asset", "assets/row.acaciadata")
                    .with_labels(vec![label.to_string()])
            })
            .collect()
    };
    state.set_assets(rows(""));
    let text = "x".repeat(1000);
    state.replace_assets_undoable("Label", rows(&text));

    let held = step_bytes(&state);
    assert!((100_000..200_000).contains(&held), "{held}");
}

#[test]
fn journaled_bytes_count_for_the_step_they_belong_to() {
    let (mut state, _) = world_with_nodes(1);
    state.history.limit = 100_000;
    let first = state.record_custom_edit("First".into());
    state.count_journal_bytes(first, 60_000);
    let second = state.record_custom_edit("Second".into());
    assert_eq!(labels(&state), ["First", "Second"]);
    state.count_journal_bytes(second, 60_000);
    assert_eq!(labels(&state), ["Second"]);

    // The journal says again and again what one open command holds.
    let scope = state.begin_operation_scope("Stroke");
    let stroke: EditorTransactionId = state.record_custom_edit("Dab".into());
    for _ in 0..10 {
        state.count_journal_bytes(stroke, 30_000);
    }
    state.end_operation_scope(scope).unwrap();
    assert_eq!(labels(&state), ["Second", "Stroke"]);

    let scope = state.begin_operation_scope("Large stroke");
    let stroke = state.record_custom_edit("Dab".into());
    state.count_journal_bytes(stroke, 80_000);
    state.end_operation_scope(scope).unwrap();
    assert_eq!(labels(&state), ["Large stroke"]);
}

/// A group holds what its commands hold.
#[test]
fn a_group_counts_every_command_in_it() {
    let (mut state, node) = world_with_nodes(1);
    let scope = state.begin_operation_scope("Group");
    state.rename_node(&node, "One").unwrap();
    state.rename_node(&node, "Two").unwrap();
    state.end_operation_scope(scope).unwrap();

    let group = &state.history.undo_stack.last().unwrap().command;
    let EditorCommand::Group { commands, .. } = group else {
        panic!("a scope ends as one group");
    };
    let held: usize = commands.iter().map(EditorCommand::held_bytes).sum();
    assert!(held > 0 && group.held_bytes() > held);
}
