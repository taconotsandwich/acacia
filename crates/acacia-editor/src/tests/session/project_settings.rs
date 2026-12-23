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
    let (mut session, _) = EditorSession::open_project(&project_dir, None).unwrap();
    session.set_settings_categories(player_settings_categories());
    assert_eq!(session.game_view_size(), GameViewSize::Free);
    session.presentation_mut().game_view.profile_index = 1;
    session.publish_snapshot();
    assert_eq!(session.game_view_sizes()[..2], [GameViewSize::Free, player(640, 360)]);
    assert_eq!(
        session.game_view_size(),
        player(640, 360),
        "the Game View opens at the player's window size"
    );

    assert!(session.set_project_setting("player/default_width", "1280").is_success());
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
    assert!(session.reread_player_settings(), "a changed stamp reads the file");
    session.publish_snapshot();
    assert_eq!(
        session.game_view_size(),
        player((320, 180)),
        "a changed stamp shows the new size"
    );
}

#[test]
fn writing_an_unset_default_setting_and_undoing_returns_the_key_to_unset() {
    use acacia_app::{SettingsFieldDef, SettingsFieldType, SettingsSchema, SettingsScope, SettingsSection};
    let temp = tempfile::tempdir().unwrap();
    let project_dir = temp.path().canonicalize().unwrap().join("sample-project");
    let (mut session, _) = EditorSession::create_project(&project_dir, None).unwrap();
    let mut defaults = acacia_binary::Table::new();
    defaults.insert("default_width".into(), acacia_binary::Value::Integer(1280));
    defaults.insert("resizable".into(), acacia_binary::Value::Boolean(true));
    let category = crate::settings_fields::SettingsCategory::new(
        "player",
        "Player",
        SettingsSchema {
            sections: vec![SettingsSection {
                title: "Window".to_string(),
                fields: vec![
                    SettingsFieldDef {
                        key: "default_width".to_string(),
                        label: "Default Width".to_string(),
                        field_type: SettingsFieldType::Int,
                        tooltip: None,
                        range: None,
                        variants: None,
                    },
                    SettingsFieldDef {
                        key: "resizable".to_string(),
                        label: "Resizable".to_string(),
                        field_type: SettingsFieldType::Bool,
                        tooltip: None,
                        range: None,
                        variants: None,
                    },
                ],
            }],
        },
    )
    .with_scope(SettingsScope::Player)
    .with_defaults(defaults);
    session.set_settings_categories(vec![category]);

    let path = project_dir.join("settings/player/player.acaciadata");
    assert!(!path.exists(), "unset keys create no authored file");
    assert_eq!(session.project_setting("player/default_width").as_deref(), Some("1280"));
    assert_eq!(session.project_setting("player/resizable").as_deref(), Some("true"));

    // Writing one unset key authors only that key; sibling unset keys remain unset on disk.
    let edited = session.set_project_setting("player/default_width", "1920");
    assert_eq!(edited.status, EditorCommandStatus::Succeeded);
    let authored = std::fs::read_to_string(&path).unwrap();
    assert!(authored.contains("default_width = 1920"), "{authored}");
    assert!(
        !authored.contains("resizable"),
        "sibling unset key stays unset: {authored}"
    );
    assert_eq!(session.project_setting("player/default_width").as_deref(), Some("1920"));
    assert_eq!(session.project_setting("player/resizable").as_deref(), Some("true"));

    // Undoing returns the authored file to absent and the projected value to the provider default.
    let undone = session.undo();
    assert_eq!(undone.status, EditorCommandStatus::Succeeded);
    assert!(!path.exists(), "undo removes the authored file created for the edit");
    assert_eq!(session.project_setting("player/default_width").as_deref(), Some("1280"));
    assert_eq!(session.project_setting("player/resizable").as_deref(), Some("true"));
}
