use super::*;

use crate::EditorTransactionId;
use crate::state::Node;
use acacia_node::{NODE_FILE_FORMAT, NodeFile, NodeHeader, NodeSettings};
use uuid::Uuid;

fn asset(id: &str, path: &str) -> AssetEntry {
    AssetEntry::new(id, id, "acacia.data.asset", path)
}

/// One node and two assets, after a rename, a label edit and a second rename.
fn edited_state() -> (EditorState, String) {
    let mut state = EditorState::default();
    let root = Uuid::new_v4().to_string();
    state.set_nodes(vec![Node::new(root.clone(), "Root")]);
    state.set_assets(vec![
        asset("a", "assets/a.acaciadata"),
        asset("b", "assets/b.acaciadata"),
    ]);
    state.rename_node(&root, "Player").unwrap();
    state.replace_assets_undoable(
        "Label a",
        vec![
            asset("a", "assets/a.acaciadata").with_labels(vec!["hero".to_string()]),
            asset("b", "assets/b.acaciadata"),
        ],
    );
    state.rename_node(&root, "Hero").unwrap();
    (state, root)
}

fn undo_steps(state: &EditorState) -> Vec<&str> {
    state
        .history
        .undo_stack
        .iter()
        .map(EditorCommand::label)
        .collect()
}

/// The rows as they are, with `b` reimported.
fn rows_with_b_rebuilt(state: &EditorState) -> Vec<AssetEntry> {
    let mut rows = state.assets.to_vec();
    rows[1] = rows[1].clone().with_import_action_sha256("rebuilt");
    rows
}

#[test]
fn a_build_that_replaces_no_row_keeps_every_step() {
    let (mut state, _) = edited_state();
    let steps = undo_steps(&state)
        .into_iter()
        .map(str::to_string)
        .collect::<Vec<_>>();
    assert_eq!(steps.len(), 3);

    state.set_refreshed_assets(state.assets.to_vec(), false);

    assert_eq!(undo_steps(&state), steps);
    state.undo();
    state.undo();
    assert_eq!(state.assets[0].labels, Vec::<String>::new());
}

#[test]
fn a_replaced_row_drops_the_asset_steps_and_keeps_the_world_steps() {
    let (mut state, root) = edited_state();

    state.set_refreshed_assets(rows_with_b_rebuilt(&state), false);

    assert_eq!(undo_steps(&state).len(), 2, "{:?}", undo_steps(&state));
    let name = |state: &EditorState| {
        let node = state.nodes.iter().find(|node| node.id == root).unwrap();
        node.name.clone()
    };
    state.undo().unwrap();
    assert_eq!(name(&state), "Player");
    state.undo().unwrap();
    assert_eq!(name(&state), "Root");
    assert!(state.undo().is_none());
    assert_eq!(state.assets[0].labels, ["hero"], "the rebuilt rows stay");
    assert_eq!(state.assets[1].import_action_sha256, "rebuilt");
}

#[test]
fn stranded_file_replays_drop_the_asset_steps() {
    let (mut state, _) = edited_state();

    state.set_refreshed_assets(state.assets.to_vec(), true);

    assert_eq!(undo_steps(&state).len(), 2);
    assert!(
        state
            .history
            .undo_stack
            .iter()
            .all(|command| matches!(command, EditorCommand::World { .. }))
    );
}

#[test]
fn a_replaced_row_drops_an_undone_asset_step_from_redo() {
    let (mut state, _) = edited_state();
    state.undo().unwrap();
    state.undo().unwrap();
    assert_eq!(state.history.redo_stack.len(), 2);

    state.set_refreshed_assets(rows_with_b_rebuilt(&state), false);

    assert_eq!(state.history.redo_stack.len(), 1);
    assert!(matches!(
        state.history.redo_stack[0],
        EditorCommand::World { .. }
    ));
    assert_eq!(undo_steps(&state).len(), 1);
}

#[test]
fn a_tag_rename_goes_only_once_a_source_it_read_changed() {
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new(Uuid::new_v4().to_string(), "Root")]);
    state.set_assets(vec![
        asset("a", "assets/a.acacia"),
        asset("b", "assets/b.acaciadata"),
    ]);
    let source = NodeFile {
        header: NodeHeader {
            id: Uuid::new_v4(),
            name: "a".to_string(),
            format_version: NODE_FILE_FORMAT,
            settings: NodeSettings::default(),
        },
        nodes: Vec::new(),
    };
    let sources = HashMap::from([("assets/a.acacia".to_string(), source)]);
    let world = state.current_world_state();
    state.execute_command(EditorCommand::TagRename {
        transaction_id: EditorTransactionId::new(),
        label: "Rename tag".to_string(),
        before: world.clone(),
        after: world,
        sources_before: sources.clone(),
        sources_after: sources,
    });

    state.set_refreshed_assets(rows_with_b_rebuilt(&state), false);
    assert_eq!(undo_steps(&state), ["Rename tag"]);

    let mut rows = state.assets.to_vec();
    rows[0] = rows[0].clone().with_import_action_sha256("rebuilt");
    state.set_refreshed_assets(rows, false);
    assert!(undo_steps(&state).is_empty());
}

#[test]
fn a_replaced_row_drops_every_edit_an_open_scope_holds_with_an_asset_step() {
    let (mut state, root) = edited_state();
    let scope = state.begin_operation_scope("Edit both");
    state.rename_node(&root, "Scoped").unwrap();
    state.replace_assets_undoable("Label b", rows_with_b_rebuilt(&state));

    let mut rows = state.assets.to_vec();
    rows[0] = rows[0].clone().with_import_action_sha256("rebuilt");
    state.set_refreshed_assets(rows, false);
    state.end_operation_scope(scope).unwrap();

    assert_eq!(undo_steps(&state).len(), 2, "{:?}", undo_steps(&state));
}
