use crate::state::{AssetEntry, EditorState, Node};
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
        .iter()
        .filter(|entry| entry.message.contains("no longer exists"))
        .cloned()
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

#[test]
fn the_nodes_the_next_game_holds_stay_selected_and_the_history_forgets_the_others() {
    let [authored, shared, gone] = [0; 3].map(|_| Uuid::new_v4().to_string());
    let node = |id: &String| Node::new(id.clone(), "Node");
    let mut state = EditorState::default();
    state.set_nodes(vec![node(&authored)]);
    let first = [node(&shared), node(&gone), node(&authored)];
    assert!(state.select_running_nodes(&[gone.clone(), shared.clone()], &first));
    state.select_node(&authored);
    state.set_inspector_locked(true);
    state.undo().unwrap();
    assert_eq!(state.selected_node_ids(), [gone.clone(), shared.clone()]);

    state.keep_selection_in(&[node(&shared), node(&authored)]);
    assert_eq!(state.selected_node_ids(), std::slice::from_ref(&shared));
    assert!(state.inspector_locked());
    state.redo().unwrap();
    state.undo().unwrap();
    assert_eq!(
        state.selected_node_ids(),
        std::slice::from_ref(&shared),
        "the history restores what the game holds"
    );

    state.keep_selection_in(&[node(&shared)]);
    assert!(
        !state.inspector_locked(),
        "a node of the open world leaves the lock too"
    );
    state.keep_selection_in(&[]);
    assert!(state.selected_node_ids().is_empty());
    assert_eq!(state.snapshot().viewport_status, "Selection cleared.");
    let entries = state.snapshot().console_entries;
    assert!(
        entries.iter().all(|entry| !entry.message.contains("no longer exists")),
        "{entries:?}"
    );
}

#[test]
fn an_asset_stays_selected_whatever_world_the_panels_show() {
    let mut state = EditorState::default();
    state.set_assets(vec![AssetEntry::new("door", "door", "Texture2D", "assets/door.png")]);
    state.select_asset("door");
    assert!(!state.targets_node());

    state.keep_selection_in(&[]);

    assert_eq!(state.snapshot().selected_asset_id, "door");
}
