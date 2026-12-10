use crate::state::{EditorState, Node};
use uuid::Uuid;

#[test]
fn open_scopes_forget_runtime_selections_without_losing_their_edits() {
    let authored = Uuid::new_v4().to_string();
    let runtime = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new(authored.clone(), "Authored")]);
    state.rename_node(&authored, "Before scope").unwrap();
    assert!(state.select_running_nodes(std::slice::from_ref(&runtime), &[Node::new(runtime.clone(), "Runtime")],));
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

#[test]
fn forgetting_a_runtime_active_node_keeps_the_authored_nodes_its_restore_selects() {
    let [kept, clicked] = [Uuid::new_v4().to_string(), Uuid::new_v4().to_string()];
    let runtime = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![
        Node::new(kept.clone(), "Kept"),
        Node::new(clicked.clone(), "Clicked"),
    ]);
    assert!(state.select_running_nodes(&[runtime.clone(), kept.clone()], &[Node::new(runtime, "Runtime")]));
    state.select_node(&clicked);
    state.forget_running_nodes();

    assert!(state.undo().is_some());
    assert_eq!(state.selected_node_ids(), std::slice::from_ref(&kept));
    assert_eq!(state.snapshot().selected_node_id, kept, "the first node kept is active");
}
