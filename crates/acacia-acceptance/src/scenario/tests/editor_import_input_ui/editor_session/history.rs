use acacia_editor::session::{EditorCommandResult, EditorCommandStatus, EditorRefreshHint};

use super::support::{
    assert_plain_success, initial_projection, project_session, renamed_projection,
    undone_rename_projection, DirectEditorFixture, CAMERA_ID,
};

const HISTORY_HINTS: &[EditorRefreshHint] = &[
    EditorRefreshHint::World,
    EditorRefreshHint::Inspector,
    EditorRefreshHint::Console,
    EditorRefreshHint::History,
];

#[test]
fn undo_and_redo_restore_exact_projections_with_one_transaction_identity() {
    let mut fixture = DirectEditorFixture::open();
    let initial = project_session(&fixture.session);
    assert_eq!(initial, initial_projection());

    let edited_result = fixture.session.rename_node(CAMERA_ID, "History Camera");
    assert_plain_success(&edited_result, "inspector", HISTORY_HINTS);
    let edited = project_session(&fixture.session);
    assert_eq!(edited, renamed_projection("History Camera"));

    let undone_result = fixture.session.undo();
    assert_history_success(&undone_result);
    let undo_replay = undone_result
        .history_replay
        .as_deref()
        .expect("undo must expose the replayed transaction");
    assert_eq!(undo_replay.label, "Rename node Camera");
    assert!(undo_replay.affected_asset_ids.is_empty());
    assert!(undo_replay.affected_paths.is_empty());
    assert!(!undo_replay.transaction_id.as_uuid().is_nil());
    let undone = project_session(&fixture.session);
    assert_eq!(undone, undone_rename_projection());

    let redone_result = fixture.session.redo();
    assert_history_success(&redone_result);
    let redo_replay = redone_result
        .history_replay
        .as_deref()
        .expect("redo must expose the replayed transaction");
    assert_eq!(redo_replay.label, "Rename node Camera");
    assert!(redo_replay.affected_asset_ids.is_empty());
    assert!(redo_replay.affected_paths.is_empty());
    assert_eq!(
        redo_replay.transaction_id, undo_replay.transaction_id,
        "undo and redo must preserve one opaque transaction identity"
    );
    let redone = project_session(&fixture.session);
    assert_eq!(redone, edited);

    fixture.finish();
}

fn assert_history_success(result: &EditorCommandResult) {
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert_eq!(result.source, "history");
    assert_eq!(result.error_kind, None);
    assert_eq!(result.refresh_hints.as_slice(), HISTORY_HINTS);
}
