use super::*;

// -- Project-settings session surface ---------------------------------

#[test]
fn with_settings_categories_injects_inspector_sections() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut session = session.with_settings_categories(player_settings_categories());

    session.select_project_settings();
    let snapshot = session.snapshot();
    assert_eq!(snapshot.inspector_target_type, "project-settings");
    assert_eq!(snapshot.inspector_sections.len(), 1);
    assert_eq!(snapshot.inspector_sections[0].title, "Player");
}

#[test]
fn session_set_project_setting_writes_and_undo_restores() {
    let temp = tempfile::tempdir().unwrap();
    // An open resolves the project to its canonical directory, which on macOS
    // is not the symlinked temp path the test hands in, and the replay reports
    // paths under the resolved one.
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_settings_categories(player_settings_categories());
    let path = project_dir.join("settings/player/player.acaciadata");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "default_width = 1600\n").unwrap();
    let before = std::fs::read(&path).unwrap();

    let result = session.set_project_setting("player/default_width", "2560");
    assert_eq!(result.status, EditorCommandStatus::Succeeded);
    let after_edit = std::fs::read(&path).unwrap();
    assert!(String::from_utf8_lossy(&after_edit).contains("default_width = 2560"));
    assert_ne!(after_edit, before);

    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    let replay = undone.history_replay.as_ref().unwrap();
    assert!(replay.affected_asset_ids.is_empty());
    assert_eq!(replay.affected_paths, vec![path.clone()]);
    assert_eq!(std::fs::read(&path).unwrap(), before);

    // Redo re-applies the edit.
    let redone = session.redo();
    assert_eq!(redone.status, EditorCommandStatus::Succeeded);
    assert_eq!(std::fs::read(&path).unwrap(), after_edit);
}

#[test]
fn session_set_project_setting_noop_when_value_unchanged() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    session.set_settings_categories(player_settings_categories());

    session.set_project_setting("player/default_width", "1600");
    let again = session.set_project_setting("player/default_width", "1600");
    assert_eq!(again.status, EditorCommandStatus::NoOp);
}

#[test]
fn the_game_view_offers_the_players_window_size_as_its_settings_change() {
    use crate::presentation::GameViewSize;
    let player = |width, height| GameViewSize::Player { width, height };
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    EditorSession::create_project(&project_dir, None).unwrap();
    let path = project_dir.join("settings/player/player.acaciadata");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    std::fs::write(&path, "default_width = 640\ndefault_height = 360\n").unwrap();
    let (mut session, _) = EditorSession::open_project(&project_dir).unwrap();
    session.set_settings_categories(player_settings_categories());
    assert_eq!(session.game_view_size(), GameViewSize::Free);
    session.presentation_mut().game_view.profile_index = 1;
    session.publish_snapshot();
    assert_eq!(
        session.game_view_sizes()[..2],
        [GameViewSize::Free, player(640, 360)]
    );
    assert_eq!(
        session.game_view_size(),
        player(640, 360),
        "the Game View opens at the player's window size"
    );

    assert!(
        session
            .set_project_setting("player/default_width", "1280")
            .is_success()
    );
    session.publish_snapshot();
    assert_eq!(session.game_view_size(), player(1280, 360));
    assert!(session.undo().is_success());
    session.publish_snapshot();
    assert_eq!(session.game_view_size(), player(640, 360));
}

#[test]
fn the_game_view_rereads_the_player_settings_only_once_their_stamp_moves() {
    use crate::presentation::GameViewSize;
    use std::time::{Duration, SystemTime};
    let player = |(width, height)| GameViewSize::Player { width, height };
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let path = project_dir.join("settings/player/player.acaciadata");
    std::fs::create_dir_all(path.parent().unwrap()).unwrap();
    let write = |text: &str, modified: SystemTime| {
        std::fs::write(&path, text).unwrap();
        let file = std::fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(modified).unwrap();
    };
    session.presentation_mut().game_view.profile_index = 1;
    let read_at = SystemTime::now() - Duration::from_secs(60);
    write("default_width = 640\ndefault_height = 360\n", read_at);
    session.publish_snapshot();
    assert_eq!(
        session.game_view_size(),
        player(crate::project::player_window_size(None)),
        "a publish reads no file"
    );
    assert!(session.reread_player_settings(), "a new file is read");
    session.publish_snapshot();
    assert_eq!(session.game_view_size(), player((640, 360)));

    // The same length and time: the stamp vouches for the last read.
    write("default_width = 320\ndefault_height = 180\n", read_at);
    assert!(
        !session.reread_player_settings(),
        "an unchanged stamp does not read the file"
    );
    session.publish_snapshot();
    assert_eq!(session.game_view_size(), player((640, 360)));

    write(
        "default_width = 320\ndefault_height = 180\n",
        read_at + Duration::from_secs(30),
    );
    assert!(
        session.reread_player_settings(),
        "a changed stamp reads the file"
    );
    session.publish_snapshot();
    assert_eq!(
        session.game_view_size(),
        player((320, 180)),
        "a changed stamp shows the new size"
    );
}

#[test]
#[cfg(feature = "editor-package-acacia-animation3d")]
fn session_sprite_animation_clip_timing_edit_rewrites_asset_and_refreshes_surfaces() {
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

#[cfg(feature = "editor-package-acacia-animation3d")]
#[test]
fn session_animation_clip3d_sample_rate_edit_rewrites_asset_and_refreshes_surfaces() {
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    enable_test_engine_package(&project_dir, "acacia-animation3d");
    session.reload_package_refresh_state().unwrap();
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
