use super::*;
use crate::state::{EditorState, Node};

fn session() -> EditorSession {
    let mut state = EditorState::default();
    state.set_project("Tree", "/tmp/tree-first", "Loaded");
    state.new_world("assets/worlds/main.acacia");
    state.set_nodes(vec![
        Node::new("root", "Root"),
        Node::new("child", "Child").with_parent_id(Some("root".into())),
    ]);
    EditorSession::from_state(state)
}

#[test]
fn captured_drop_uses_shared_rows_and_commits_once() {
    let mut session = session();
    let before = session.snapshot().nodes;
    assert!(session.begin_hierarchy_drag("child"));
    let (result, drop) = session.finish_hierarchy_drag(0, DropPosition::Before);
    assert!(result.is_success(), "{result:?}");
    let drop = drop.unwrap();
    assert_eq!(drop.source_id, "child");
    assert_eq!(drop.target_id, "root");
    let after = session.snapshot().nodes;
    assert!(
        after
            .iter()
            .find(|node| node.id == "child")
            .unwrap()
            .parent_id
            .is_none()
    );
    assert!(
        !session
            .finish_hierarchy_drag(0, DropPosition::Inside)
            .0
            .is_success()
    );
    session.undo();
    assert_eq!(session.snapshot().nodes, before);
    session.redo();
    assert_eq!(session.snapshot().nodes, after);
}

#[test]
fn changed_rows_project_or_filter_discard_captured_drop() {
    for change in 0..4 {
        let mut session = session();
        assert!(session.begin_hierarchy_drag("child"));
        match change {
            0 => session.presentation_mut().hierarchy.toggle("root"),
            1 => session
                .workspace
                .state
                .set_project("Other", "/tmp/tree-second", "Loaded"),
            2 => session.presentation_mut().hierarchy.filter = "Root".into(),
            _ => session
                .workspace
                .state
                .set_world_document_path("assets/worlds/other.acacia")
                .unwrap(),
        }
        let before = session.snapshot();
        let (result, drop) = session.finish_hierarchy_drag(0, DropPosition::Before);
        assert!(!result.is_success());
        assert!(drop.is_none());
        assert_eq!(session.snapshot().nodes, before.nodes);
        assert_eq!(session.snapshot().undo_label, before.undo_label);
    }
}

#[test]
fn cancellation_and_invalid_indices_cannot_move_nodes() {
    let mut session = session();
    assert!(!session.begin_hierarchy_drag("missing"));
    let before = session.snapshot().nodes;
    assert!(session.begin_hierarchy_drag("child"));
    session.cancel_hierarchy_drag();
    assert!(
        !session
            .finish_hierarchy_drag(0, DropPosition::Before)
            .0
            .is_success()
    );
    for index in [-1, i32::MAX] {
        assert!(session.begin_hierarchy_drag("child"));
        assert!(
            !session
                .finish_hierarchy_drag(index, DropPosition::Before)
                .0
                .is_success()
        );
    }
    assert_eq!(session.snapshot().nodes, before);
}
