//! Making a clip is one undo step that takes the clip's file away.

use acacia_editor::session::AssetCreation;
use acacia_editor::session::fixture::assert_creation_is_one_undo_step;

use super::clip_preview::{import_rig, open_clip};
use super::*;

fn animated_project(temp: &tempfile::TempDir) -> EditorSession {
    crate::initialize_editor_registry();
    let root = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    enable_test_engine_package(&root, "acacia-animation3d");
    session.reload_packages().unwrap();
    session
}

#[test]
fn creating_an_animation_clip_is_one_undo_step() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = animated_project(&temp);
    assert_creation_is_one_undo_step(&mut session, |session| {
        session.create_and_select_asset(AssetCreation::AnimationClip)
    });
}

#[cfg(feature = "animation2d")]
#[test]
fn creating_a_sprite_clip_is_one_undo_step() {
    let temp = tempfile::tempdir().unwrap();
    let mut session = animated_project(&temp);
    enable_test_engine_package(&temp.path().join("project"), "acacia-animation2d");
    session.reload_packages().unwrap();
    assert_creation_is_one_undo_step(&mut session, |session| {
        session.create_and_select_asset(AssetCreation::SpriteClip)
    });
}

/// The copy and its selection are one step: undo takes the copy's file away
/// and goes back to the imported clip, and redo makes the same copy again.
#[test]
fn making_an_editable_copy_is_one_undo_step() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let root = temp.path().join("project");
    let (mut session, _) = EditorSession::create_project(&root, None).unwrap();
    let (imported, _) = import_rig(&mut session, &root, "hero");
    open_clip(&mut session, imported);
    let before = session.snapshot().undo_label;

    let made = session.make_editable_clip_copy();
    assert!(made.is_success(), "{made:?}");
    let copy = session.snapshot().selected_asset_id;
    let file = root.join("assets/animations/hero_0_edit.acaciadata");
    let bytes = std::fs::read(&file).unwrap();
    assert_eq!(session.snapshot().undo_label, "Make editable copy");

    assert!(session.undo().is_success());
    let undone = session.snapshot();
    assert!(!file.exists());
    assert!(undone.assets.iter().all(|asset| asset.id != copy));
    assert_eq!(undone.selected_asset_id, imported.to_string());
    assert_eq!(undone.undo_label, before);

    assert!(session.redo().is_success());
    assert_eq!(std::fs::read(&file).unwrap(), bytes);
    assert_eq!(session.snapshot().selected_asset_id, copy);
}
