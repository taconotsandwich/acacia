use super::*;
use crate::state::{EditorState, Node};

fn session() -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Rename", "/tmp/rename", "Loaded");
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![Node::new("a", "First"), Node::new("b", "Second")]);
    EditorSession::from_state(state)
}

#[test]
fn rename_captures_the_target_and_is_one_undoable_command() {
    let mut session = session();
    session.begin_node_rename("a");
    assert_eq!(
        session.snapshot().presentation.rename.unwrap().text,
        "First"
    );
    assert!(session.finish_node_rename("a", "Changed").is_success());
    assert!(!session.finish_node_rename("b", "Wrong").is_success());
    let nodes = session.snapshot().nodes;
    assert_eq!(nodes[0].name, "Changed");
    assert_eq!(nodes[1].name, "Second");
    session.undo();
    assert_eq!(session.snapshot().nodes[0].name, "First");
    session.redo();
    assert_eq!(session.snapshot().nodes[0].name, "Changed");
}

#[test]
fn cancelled_retargeted_and_replaced_document_renames_do_not_mutate() {
    for change in 0..3 {
        let mut session = session();
        session.begin_node_rename("a");
        match change {
            0 => session.cancel_rename(RenameKind::Node, "a"),
            1 => session.begin_node_rename("b"),
            _ => session
                .workspace
                .state
                .set_world_document_path("assets/worlds/other.acacia")
                .unwrap(),
        }
        let before = session.snapshot();
        assert!(!session.finish_node_rename("a", "Wrong").is_success());
        assert_eq!(session.snapshot().nodes, before.nodes);
        assert_eq!(session.snapshot().undo_label, before.undo_label);
    }
}
