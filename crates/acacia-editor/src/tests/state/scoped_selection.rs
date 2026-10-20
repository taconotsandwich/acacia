use crate::state::{EditorState, Node};
use uuid::Uuid;

#[test]
fn open_scopes_forget_runtime_selections_without_losing_their_edits() {
    let authored = Uuid::new_v4().to_string();
    let runtime = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new(authored.clone(), "Authored")]);
    state.rename_node(&authored, "Before scope").unwrap();
    assert!(state.select_running_nodes(
        std::slice::from_ref(&runtime),
        &[Node::new(runtime.clone(), "Runtime")],
    ));
    let outer = state.begin_operation_scope("Edit while running");
    state.rename_node(&authored, "Scoped").unwrap();
    let inner = state.begin_operation_scope("Select authored");
    state.select_node(&authored);
    state.forget_running_nodes();
    state.end_operation_scope(inner).unwrap();
    state.end_operation_scope(outer).unwrap();

    state.undo().unwrap();
    assert_eq!(state.snapshot().nodes[0].name, "Before scope");
    assert!(state.selected_node_ids().is_empty());
    state.undo().unwrap();
    assert_eq!(state.snapshot().nodes[0].name, "Authored");
    state.redo().unwrap();
    state.redo().unwrap();
    assert_eq!(state.snapshot().nodes[0].name, "Scoped");
    assert_eq!(state.selected_node_ids(), [authored]);
    let warnings = state
        .snapshot()
        .console_entries
        .into_iter()
        .filter(|entry| entry.message.contains("no longer exists"))
        .collect::<Vec<_>>();
    assert!(warnings.is_empty(), "{warnings:?}");
}
