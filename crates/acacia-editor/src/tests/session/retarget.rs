use super::*;
use crate::retarget_authoring::RetargetMapDocument;
use acacia_animation3d::retarget::{RetargetMapDescriptor, UnmappedBonePolicy};

fn session_with_draft() -> EditorSession {
    let document = RetargetMapDocument::new(RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: vec![],
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    })
    .unwrap();
    let mut draft = RetargetEditorSession::new(AssetId::new(), "map.acaciadata".into(), document);
    let changed = draft
        .document()
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    draft.replace_draft(changed);
    let mut session = EditorSession::default();
    session.workspace.retarget = Some(draft);
    session
}

#[test]
fn selection_and_failed_reload_cannot_drop_unsaved_mapping_work() {
    let mut session = session_with_draft();
    let saved_draft = session
        .workspace
        .retarget
        .as_ref()
        .unwrap()
        .document()
        .source_bytes()
        .to_vec();
    session.clear_selection();
    assert!(session.has_unsaved_retarget());
    assert!(!session.open_retarget_map(AssetId::new()).is_success());
    assert!(!session.reload_retarget_map(false).is_success());
    assert!(!session.reload_retarget_map(true).is_success());
    assert!(!session.close_retarget_map(false).is_success());
    assert_eq!(
        session
            .workspace
            .retarget
            .as_ref()
            .unwrap()
            .document()
            .source_bytes(),
        saved_draft
    );
    assert!(session.close_retarget_map(true).is_success());
    assert!(!session.has_unsaved_retarget());
}

#[test]
fn replacement_preflight_preserves_draft_and_apply_failure_keeps_undo_available() {
    let mut session = session_with_draft();
    assert!(matches!(
        session.preflight_project_replacement(),
        Err(super::super::ProjectReplacementError::UnsavedRetargetDraft)
    ));
    assert!(!session.apply_retarget_map().is_success());
    assert!(session.has_unsaved_retarget());
    assert!(session.retarget_snapshot().unwrap().can_undo);
    assert!(session.undo_retarget_draft().is_success());
    assert!(!session.has_unsaved_retarget());
    assert!(session.preflight_project_replacement().is_ok());
}

#[test]
fn missing_preview_dependencies_report_failure_without_discarding_the_draft() {
    let mut session = session_with_draft();
    let before = session.retarget_snapshot().unwrap();
    assert!(
        !session
            .set_retarget_preview_clip(AssetId::new())
            .is_success()
    );
    let after = session.retarget_snapshot().unwrap();
    assert!(after.preview.unwrap().pose.is_err());
    assert_eq!(after.descriptor, before.descriptor);
    assert!(after.dirty && after.can_undo);
    assert!(!session.scrub_retarget_preview(0.5).is_success());
}

#[test]
fn undoing_creation_closes_a_clean_map_but_retains_an_unsaved_draft() {
    let directory = tempfile::tempdir().unwrap();
    let missing_path = directory.path().join("created.acaciadata");
    let mut session = session_with_draft();
    let draft = session.workspace.retarget.as_mut().unwrap();
    let asset_id = draft.asset_id();
    let document = draft.document().clone();
    session.workspace.retarget = Some(RetargetEditorSession::new(
        asset_id,
        missing_path.clone(),
        document,
    ));
    let mut replay = crate::EditorHistoryReplay::command(
        crate::EditorTransactionId::default(),
        "Create retarget map",
    );
    replay.add_asset(asset_id);
    replay.add_path(missing_path);
    session.reload_retarget_after_history_replay(Some(&replay));
    assert!(session.retarget_snapshot().is_none());

    let mut session = session_with_draft();
    let before = session.retarget_snapshot().unwrap();
    replay.add_asset(before.asset_id);
    session.reload_retarget_after_history_replay(Some(&replay));
    let after = session.retarget_snapshot().unwrap();
    assert_eq!(after.descriptor, before.descriptor);
    assert!(after.dirty && after.can_undo);
}
