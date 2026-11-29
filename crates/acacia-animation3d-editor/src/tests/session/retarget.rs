use super::*;
use crate::retarget_authoring::RetargetEditorSnapshot;
use acacia_animation3d::retarget::{RetargetMapDescriptor, UnmappedBonePolicy};
use acacia_editor::session::ProjectReplacementError;

fn document() -> RetargetMapDocument {
    RetargetMapDocument::new(RetargetMapDescriptor {
        source_skeleton: AssetId::new(),
        target_skeleton: AssetId::new(),
        mappings: vec![],
        chains: Vec::new(),
        unmapped_bones: UnmappedBonePolicy::RestPose,
        rest_alignment: glam::Quat::IDENTITY,
        translation_scale: 1.0,
        root_motion: None,
    })
    .unwrap()
}

fn session_with(draft: RetargetEditorSession) -> EditorSession {
    crate::initialize_editor_registry();
    let mut session = EditorSession::default();
    open_retarget_preview(&mut session, draft);
    session
}

fn session_with_draft() -> EditorSession {
    let mut draft = RetargetEditorSession::new(AssetId::new(), "map.acaciadata".into(), document());
    let changed = draft
        .document()
        .edited(RetargetMapEdit::TranslationScale(2.0))
        .unwrap();
    draft.replace_draft(changed);
    session_with(draft)
}

#[test]
fn selection_and_failed_reload_cannot_drop_unsaved_mapping_work() {
    let mut session = session_with_draft();
    let saved_draft = session.retarget_snapshot().unwrap().source_sha256;
    session.clear_selection();
    assert!(session.has_unsaved_retarget());
    assert!(!session.open_retarget_map(AssetId::new()).is_success());
    assert!(!session.reload_retarget_map(false).is_success());
    assert!(!session.reload_retarget_map(true).is_success());
    assert!(!session.close_retarget_map(false).is_success());
    assert_eq!(
        session.retarget_snapshot().unwrap().source_sha256,
        saved_draft
    );
    assert!(session.close_retarget_map(true).is_success());
    assert!(!session.has_unsaved_retarget());
    assert!(session.preview_owners().is_empty());
}

#[test]
fn replacement_preflight_preserves_draft_and_apply_failure_keeps_undo_available() {
    let mut session = session_with_draft();
    assert!(matches!(
        session.preflight_project_replacement(),
        Err(ProjectReplacementError::UnsavedPreview {
            title: "Unapplied Retarget Map"
        })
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
    let asset_id = AssetId::new();
    let mut session = session_with(RetargetEditorSession::new(
        asset_id,
        missing_path.clone(),
        document(),
    ));
    // Undoing the creation replays it: the map's asset and its source go.
    session.replace_previewed_assets(&[asset_id], std::slice::from_ref(&missing_path));
    assert!(session.retarget_snapshot().is_none());
    assert!(session.preview_owners().is_empty());

    let mut session = session_with_draft();
    let before = session.retarget_snapshot().unwrap();
    session.replace_previewed_assets(&[asset_id, before.asset_id], &[missing_path]);
    let after = session.retarget_snapshot().unwrap();
    assert_eq!(after.descriptor, before.descriptor);
    assert!(after.dirty && after.can_undo);
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.message.starts_with("The retarget source changed."))
    );
}

#[test]
fn an_unreadable_source_under_a_clean_map_keeps_it_open_and_says_why() {
    let directory = tempfile::tempdir().unwrap();
    let path = directory.path().join("map.acaciadata");
    std::fs::write(&path, b"not a retarget map").unwrap();
    let asset_id = AssetId::new();
    let mut session = session_with(RetargetEditorSession::new(asset_id, path, document()));

    session.replace_previewed_assets(&[asset_id], &[]);

    assert_eq!(session.preview_owners().len(), 1);
    assert!(session.retarget_snapshot().is_some());
    assert!(
        session
            .snapshot()
            .console_entries
            .iter()
            .any(|entry| entry.source == "retarget")
    );
}

#[test]
fn the_draft_asks_only_while_it_holds_unapplied_work() {
    let mut session = session_with_draft();
    let unsaved = session.unsaved_preview().unwrap();
    assert_eq!(unsaved.prompt.title, "Unapplied Retarget Map");
    assert_eq!(
        unsaved.prompt.description,
        "Apply the retarget draft? No discards it; Cancel keeps editing."
    );
    assert_eq!(unsaved.owner, session.preview_owners()[0].id);

    assert!(session.undo_retarget_draft().is_success());
    assert_eq!(session.unsaved_preview(), None);
}

#[test]
fn discarding_through_the_preview_closes_the_draft() {
    let mut session = session_with_draft();
    let unsaved = session.unsaved_preview().unwrap();

    assert!(session.close_preview(unsaved.owner).is_success());

    assert!(session.retarget_snapshot().is_none());
    assert!(session.preflight_project_replacement().is_ok());
}

#[test]
fn applying_through_the_preview_reports_failure_and_stays_open() {
    let mut session = session_with_draft();
    let unsaved = session.unsaved_preview().unwrap();

    assert!(!session.apply_preview(unsaved.owner).is_success());

    assert_eq!(session.preview_owners()[0].id, unsaved.owner);
    assert!(session.has_unsaved_retarget());
}

#[test]
fn the_panel_shows_the_draft_only_while_it_is_open() {
    let mut session = session_with_draft();
    assert_eq!(
        session
            .snapshot()
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned(),
        session.retarget_snapshot()
    );
    assert!(session.retarget_snapshot().is_some());
    assert_eq!(session.preview_owners()[0].domain, "retarget");

    assert!(session.close_retarget_map(true).is_success());
    assert_eq!(
        session
            .snapshot()
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned(),
        None
    );
}

#[test]
fn replacing_the_project_ends_a_clean_draft() {
    crate::initialize_editor_registry();
    let directory = tempfile::tempdir().unwrap();
    let (mut session, _) =
        EditorSession::create_project(directory.path().join("first"), None).unwrap();
    open_retarget_preview(
        &mut session,
        RetargetEditorSession::new(AssetId::new(), "map.acaciadata".into(), document()),
    );
    let second = directory.path().join("second");
    EditorSession::create_project(&second, None).unwrap();

    session.replace_project(&second).unwrap();

    assert!(session.preview_owners().is_empty());
    assert_eq!(
        session
            .snapshot()
            .extensions
            .get::<RetargetEditorSnapshot>()
            .cloned(),
        None
    );
}

#[test]
fn closing_when_nothing_is_open_changes_nothing() {
    crate::initialize_editor_registry();
    let mut session = EditorSession::default();
    assert_eq!(
        session.close_retarget_map(false).status,
        acacia_editor::session::EditorCommandStatus::NoOp
    );
    assert!(!session.apply_retarget_map().is_success());
}
