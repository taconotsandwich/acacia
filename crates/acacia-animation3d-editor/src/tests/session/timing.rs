//! A clip's sample rate and key durations, edited from the Animation
//! panel's settings row.

use acacia_editor::session::EditorCommandStatus;

use super::*;

#[test]
fn session_sprite_animation_clip_timing_edit_rewrites_asset_and_refreshes_surfaces() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let relative_path = "assets/sprites/idle.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation2d.spriteanimationclip\"\n\
             schema = \"acacia.sprite_animation_clip\"\n\
             name = \"idle\"\n\
             repeat_count = 0\n\
             direction = \"forward\"\n\n\
             [[frames]]\n\
             sprite = \"sprites/hero.png#sprite/idle0\"\n\
             duration = 0.125\n",
    )
    .unwrap();
    let registered = session.register_asset(relative_path);
    assert_eq!(registered.status, EditorCommandStatus::Succeeded);
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .expect("registered animation asset")
        .id
        .clone();
    session.select_asset(&asset_id);

    let stamp = session.snapshot().animation_selection.sample_rate_stamp;
    let result = session.edit_animation_sample_rate(&stamp, "12");
    assert!(
        !session
            .edit_animation_sample_rate(&stamp, "24")
            .is_success()
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(
        std::fs::read_to_string(&source)
            .unwrap()
            .contains("duration = 0.08333333333333333")
    );
    let after_rate = std::fs::read(&source).unwrap();
    let stamp = session.snapshot().animation_selection.duration_stamp;
    assert!(
        session
            .edit_animation_key_duration(&stamp, "0.25")
            .is_success()
    );
    assert!(
        !session
            .edit_animation_key_duration(&stamp, "0.5")
            .is_success()
    );
    assert_eq!(
        session
            .snapshot()
            .animation_selection
            .selected
            .unwrap()
            .duration,
        0.25
    );
    assert!(session.undo().is_success());
    assert_eq!(std::fs::read(&source).unwrap(), after_rate);
}

#[test]
fn session_animation_clip3d_sample_rate_edit_rewrites_asset_and_refreshes_surfaces() {
    crate::initialize_editor_registry();
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-animation3d");
    session.reload_packages().unwrap();
    let relative_path = "assets/animations/move.acaciadata";
    let source = project_dir.join(relative_path);
    std::fs::create_dir_all(source.parent().unwrap()).unwrap();
    std::fs::write(
        &source,
        "type = \"acacia.animation3d.animationclip3d\"\n\
             schema = \"acacia.animation_clip_3d.v1\"\n\
             duration = 1.0\n\
             sample_rate = 24.0\n\
             loop_mode = \"Loop\"\n",
    )
    .unwrap();
    let registered = session.register_asset(relative_path);
    assert_eq!(registered.status, EditorCommandStatus::Succeeded);
    let asset_id = session
        .snapshot()
        .assets
        .iter()
        .find(|asset| asset.path == relative_path)
        .expect("registered animation asset")
        .id
        .clone();
    session.select_asset(&asset_id);

    let stamp = session.snapshot().animation_selection.sample_rate_stamp;
    let result = session.edit_animation_sample_rate(&stamp, "48");
    assert!(
        !session
            .edit_animation_sample_rate(&stamp, "60")
            .is_success()
    );

    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    assert!(result.refresh_hints.contains(&EditorRefreshHint::World));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Assets));
    assert!(result.refresh_hints.contains(&EditorRefreshHint::Inspector));
    assert!(
        std::fs::read_to_string(&source)
            .unwrap()
            .contains("sample_rate = 48.0")
    );
}
