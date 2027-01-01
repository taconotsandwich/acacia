use acacia_editor_runtime::RuntimePlayBackend;
use acacia_input::Input;
use acacia_input::engine::InputState;

#[test]
fn scripting_play_app_loads_authored_input_settings() {
    crate::initialize_editor_registry();
    let project = tempfile::tempdir().unwrap();
    let settings_dir = project.path().join("settings/project");
    std::fs::create_dir_all(&settings_dir).unwrap();
    std::fs::write(
        settings_dir.join("input.acaciadata"),
        r#"
type = "acacia.input.inputsettings"
log_capacity = 120

[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
"#,
    )
    .unwrap();

    let mut app = RuntimePlayBackend::build_scripting_app();
    acacia_app::load_authored_runtime_settings(
        &mut app.world,
        project.path(),
        |_| true,
        acacia_app::UnownedProjectSettings::Reject,
    )
    .unwrap_or_else(|report| panic!("{}", report.summary()));
    {
        let mut input = app.world.resource_mut::<Input>();
        let input = InputState::of_mut(&mut input);
        assert!(input.action_maps.maps.is_empty());
        let asset=acacia_input::config::InputConfig::from_asset_toml(r#"
type = "acacia.input.inputactionmap"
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

    let input_res = app.world.resource::<Input>();
    let input = InputState::of(&input_res);
    assert_eq!(
        input
            .action_maps
            .schemes
            .iter()
            .find(|scheme| acacia_input::engine::control_scheme_default(scheme))
            .map(|scheme| scheme.name.as_str()),
        Some("KeyboardMouse")
    );
    let player = input.action_maps.maps.get("Player").expect("Player action map loaded");
    assert!(player.actions.contains_key("Move"), "Player/Move action loaded");
    assert!(player.actions.contains_key("Click"), "Player/Click action loaded");
}
