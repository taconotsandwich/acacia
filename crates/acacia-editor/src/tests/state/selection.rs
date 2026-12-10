use super::{EditorState, Node, SelectionState};
use uuid::Uuid;

fn multi_selected_state() -> EditorState {
    let ids = [Uuid::new_v4().to_string(), Uuid::new_v4().to_string()];
    let mut state = EditorState::default();
    state.set_nodes(vec![Node::new(ids[0].clone(), "A"), Node::new(ids[1].clone(), "B")]);
    state.select_nodes(&ids);
    state
}

#[test]
fn restoring_a_missing_node_clears_the_multi_selection() {
    let mut state = multi_selected_state();
    state.apply_selection_state(&SelectionState::node("missing".to_string()), "Restored");
    assert!(state.selected_node_ids().is_empty());
    let snapshot = state.snapshot();
    assert!(snapshot.selected_node_id.is_empty());
    assert!(snapshot.selected_node_ids.is_empty());
    assert!(snapshot.selected_asset_id.is_empty());
}

#[test]
fn restoring_a_missing_asset_clears_the_multi_selection() {
    let mut state = multi_selected_state();
    state.apply_selection_state(&SelectionState::asset("missing".to_string()), "Restored");
    assert!(state.selected_node_ids().is_empty());
    let snapshot = state.snapshot();
    assert!(snapshot.selected_node_id.is_empty());
    assert!(snapshot.selected_node_ids.is_empty());
    assert!(snapshot.selected_asset_id.is_empty());
}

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

#[test]
fn selection_history_restores_membership_when_the_active_node_stays_the_same() {
    let mut state = multi_selected_state();
    let both = state.selected_node_ids().to_vec();
    let active = &both[..1];
    state.select_nodes(active);

    assert!(state.undo().is_some());
    assert_eq!(state.selected_node_ids(), both);
    assert_eq!(state.snapshot().selected_node_id, both[0]);

    assert!(state.redo().is_some());
    assert_eq!(state.selected_node_ids(), active);
    assert_eq!(state.snapshot().selected_node_id, both[0]);
}
