use super::*;

#[test]
fn parses_project_and_player_settings_scopes() {
    assert_eq!(
        project_setting_identity("settings/project/input.acaciadata").unwrap(),
        (SettingsScope::Project, "input".to_string())
    );
    assert_eq!(
        project_setting_identity("settings/player/player.acaciadata").unwrap(),
        (SettingsScope::Player, "player".to_string())
    );
}

#[test]
fn rejects_non_runtime_and_malformed_settings_paths() {
    for path in [
        "settings/user/editor.acaciadata",
        "input.acaciadata",
        "settings/project/../player/input.acaciadata",
        "settings/project/input.toml",
    ] {
        assert!(project_setting_identity(path).is_err(), "accepted {path}");
    }
}
