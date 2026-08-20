use super::{EditorState, Node};
use uuid::Uuid;

#[test]
fn select_nodes_tracks_a_set_that_collapses_on_single_select() {
    let a = Uuid::new_v4().to_string();
    let b = Uuid::new_v4().to_string();
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new(a.clone(), "A"), Node::new(b.clone(), "B")]);

    // Multi-select: both tracked, the first is the active node.
    state.select_nodes(&[a.clone(), b.clone()]);
    assert_eq!(state.selected_node_ids(), [a.clone(), b.clone()]);
    let snap = state.snapshot();
    assert_eq!(snap.selected_node_id, a);
    assert_eq!(snap.selected_node_ids, vec![a.clone(), b.clone()]);

    // A plain single-select collapses the set to that node.
    state.select_node(&b);
    assert_eq!(state.selected_node_ids(), std::slice::from_ref(&b));
    assert_eq!(state.snapshot().selected_node_ids, vec![b.clone()]);

    // Unknown ids are dropped from the set.
    state.select_nodes(&[a.clone(), "missing".to_string()]);
    assert_eq!(state.selected_node_ids(), [a]);

    // Clearing empties the set.
    state.clear_selection();
    assert!(state.selected_node_ids().is_empty());
}
