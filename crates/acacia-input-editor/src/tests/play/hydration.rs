use acacia_editor_runtime::RuntimePlayBackend;
use acacia_input::InputResource;

#[test]
fn scripting_play_app_loads_authored_input_settings() {
    let project = tempfile::tempdir().unwrap();
    let settings_dir = project.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("input.acaciadata"),
        r#"
type = "InputSettings"
log_capacity = 120

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    acacia_app::load_all_authored_settings(&mut app.world, project.path());
    {
        let input = app.world.resource_mut::<InputResource>();
        assert!(input.action_maps.maps.is_empty());
        let asset=acacia_input::config::InputConfig::from_asset_toml(r#"
type = "InputActionMapAsset"
[maps.Player.actions.Move]
type = "Vector2"

[[maps.Player.actions.Move.bindings]]
scheme = "KeyboardMouse"
composite = "Directions"
parts = { up = "Keyboard/ArrowUp", down = "Keyboard/ArrowDown", left = "Keyboard/ArrowLeft", right = "Keyboard/ArrowRight" }

[maps.Player.actions.Click]
type = "Button"

[[maps.Player.actions.Click.bindings]]
scheme = "KeyboardMouse"
path = "Mouse/LeftButton"
"#).unwrap();
        let prepared = input.prepare_asset_maps("player", &asset).unwrap();
        input.apply_prepared_asset_maps(prepared);
    }

    let input = app.world.resource::<InputResource>();
    assert_eq!(
        input
            .action_maps
            .schemes
            .iter()
            .find(|scheme| scheme.default)
            .map(|scheme| scheme.name.as_str()),
        Some("KeyboardMouse")
    );
    let player = input
        .action_maps
        .maps
        .get("Player")
        .expect("Player action map loaded");
    assert!(
        player.actions.contains_key("Move"),
        "Player/Move action loaded"
    );
    assert!(
        player.actions.contains_key("Click"),
        "Player/Click action loaded"
    );
}
