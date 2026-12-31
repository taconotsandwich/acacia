use std::sync::Arc;

use crate::state::{AssetEntry, EditorState, Node};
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
        &[Arc::new(Node::new(runtime.clone(), "Runtime"))],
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
    assert!(state.select_running_nodes(
        &[runtime.clone(), kept.clone()],
        &[Arc::new(Node::new(runtime, "Runtime"))]
    ));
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
    let first = [node(&shared), node(&gone), node(&authored)].map(Arc::new);
    assert!(state.select_running_nodes(&[gone.clone(), shared.clone()], &first));
    state.select_node(&authored);
    state.set_inspector_locked(true);
    state.undo().unwrap();
    assert_eq!(state.selected_node_ids(), [gone.clone(), shared.clone()]);

    state.keep_selection_in(&[node(&shared), node(&authored)].map(Arc::new));
    assert_eq!(state.selected_node_ids(), std::slice::from_ref(&shared));
    assert!(state.inspector_locked());
    state.redo().unwrap();
    state.undo().unwrap();
    assert_eq!(
        state.selected_node_ids(),
        std::slice::from_ref(&shared),
        "the history restores what the game holds"
    );

    state.keep_selection_in(&[Arc::new(node(&shared))]);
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

#[test]
fn abortable_operation_scope_commits_one_step_or_aborts_to_zero_undo_steps() {
    use crate::session::EditorSession;
    use acacia_editor_protocol::viewport::SnapSettings;

    let mut session = EditorSession::new();
    assert!(session.new_world(None).is_success());
    let (created, node_id) = session.create_node_with_preset("Target", &[], crate::state::NodeDimension::D3);
    assert!(created.is_success());
    let node_id = node_id.unwrap();
    assert!(session.select_node(&node_id).is_success());

    // Raw viewport snapping starts unset and converts to default wire SnapSettings on the host.
    assert_eq!(session.viewport_snapping(), None);
    assert_eq!(crate::host::viewport_snap_settings(&session), SnapSettings::default());

    // Clear prior creation history so undo stack starts empty.
    let clear = crate::host::EditorHost::new().dispatch(
        &mut session,
        acacia_editor_protocol::EditorHostRequest::new("Acacia.Editor.Session.Undo.Clear"),
    );
    assert!(clear.is_success());
    assert!(!session.snapshot().can_undo);

    // An aborted scope rolls back edits (including leaked inner scopes) and leaves 0 undo/redo steps.
    let scope = session.begin_abortable_operation_scope("Drag target");
    assert!(session.rename_node(&node_id, "Step 1").is_success());
    let _leaked_inner = session.begin_operation_scope("Nested");
    assert!(session.rename_node(&node_id, "Step 2").is_success());
    let aborted = session.abort_operation_scope(scope);
    assert!(aborted.is_success(), "{}", aborted.message);
    assert_eq!(session.operation_scope_depth(), 0);
    assert_eq!(session.snapshot().selected_node_name, "Target");
    assert!(!session.snapshot().can_undo);
    assert!(!session.snapshot().can_redo);

    // An empty committed scope leaves 0 undo steps.
    let empty = session.begin_abortable_operation_scope("No edits");
    assert!(session.end_abortable_operation_scope(empty).is_success());
    assert!(!session.snapshot().can_undo);

    // Multiple edits inside one committed scope collapse into one undo step with the scope label.
    let drag = session.begin_abortable_operation_scope("Move vertex");
    assert!(session.rename_node(&node_id, "Moved 1").is_success());
    assert!(session.rename_node(&node_id, "Moved 2").is_success());
    assert!(session.end_abortable_operation_scope(drag).is_success());
    assert_eq!(session.operation_scope_depth(), 0);
    assert_eq!(session.snapshot().selected_node_name, "Moved 2");
    assert_eq!(session.editor_state().next_undo_label(), Some("Move vertex"));
    assert!(session.undo().is_success());
    assert_eq!(session.snapshot().selected_node_name, "Target");
    assert!(!session.snapshot().can_undo);
}
