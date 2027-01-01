#[test]
fn settings_schemes_keep_declaration_order_through_binary_baking() {
    let source = r#"
[input.schemes.Zulu]
requires = ["Gamepad"]
default = true
[input.schemes.Alpha]
requires = ["Keyboard", "Mouse"]
[input.schemes.Middle]
requires = ["TouchScreen"]
"#;
    let config = InputConfig::from_toml(source).unwrap();
    let (maps, _, _) = config.build(&mut ControlPathInterner::new()).unwrap();
    assert_eq!(
        maps.schemes
            .iter()
            .map(|scheme| scheme.name.as_str())
            .collect::<Vec<_>>(),
        ["Zulu", "Alpha", "Middle"]
    );
    let root = acacia_app::settings::decode_authored_settings_table(source.as_bytes()).unwrap();
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(root)).unwrap();
    let root = acacia_app::settings::decode_settings_table(&bytes).unwrap();
    let config = InputConfig::from_value(acacia_binary::Value::Table(root)).unwrap();
    let (maps, _, _) = config.build(&mut ControlPathInterner::new()).unwrap();
    assert_eq!(
        maps.schemes
            .iter()
            .map(|scheme| scheme.name.as_str())
            .collect::<Vec<_>>(),
        ["Zulu", "Alpha", "Middle"]
    );
}

#[test]
fn two_default_schemes_are_a_config_error() {
    let error = InputConfig::from_toml(
        r#"
[input.schemes.One]
requires = ["Keyboard"]
default = true
[input.schemes.Two]
requires = ["Gamepad"]
default = true
"#,
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("exactly one default"), "{error}");
}

#[test]
fn declared_schemes_without_a_default_are_a_config_error() {
    let error = InputConfig::from_toml("[input.schemes.One]\nrequires=[\"Keyboard\"]\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("exactly one default"), "{error}");
}

#[test]
fn unknown_input_keys_get_the_generic_unknown_field_error() {
    use acacia_app::SettingsProvider;
    let asset = InputConfig::from_asset_toml("[schemes.Gamepad]\nrequires=[\"Gamepad\"]\n")
        .unwrap_err()
        .to_string();
    assert!(asset.contains("unknown field `schemes`"), "{asset}");
    let project = InputConfig::from_toml("[input.maps.Gameplay]\n")
        .unwrap_err()
        .to_string();
    assert!(project.contains("unknown field `maps`"), "{project}");
    let root = acacia_binary::Table::from([(
        "default_scheme".into(),
        acacia_binary::Value::String("KeyboardMouse".into()),
    )]);
    let settings = crate::InputSettings::from_settings_table(&root)
        .unwrap_err()
        .to_string();
    assert!(settings.contains("unknown field `default_scheme`"), "{settings}");
}

#[test]
fn nested_input_asset_tables_refuse_unknown_keys() {
    for source in [
        "[maps.Gameplay]\nstray = 1\n",
        "[maps.Gameplay.actions.Jump]\ntype = \"Button\"\nstray = 1\n",
        "[maps.Gameplay.actions.Jump]\ntype = \"Button\"\n[[maps.Gameplay.actions.Jump.bindings]]\npath = \"Keyboard/Space\"\nstray = 1\n",
        "[maps.Gameplay.actions.Move]\ntype = \"Axis\"\n[[maps.Gameplay.actions.Move.bindings]]\ncomposite = \"TwoKey\"\nparts = { negative = \"Keyboard/KeyA\", positive = \"Keyboard/KeyD\", stray = \"Keyboard/KeyW\" }\n",
    ] {
        let error = InputConfig::from_asset_toml(source)
            .unwrap_err()
            .to_string();
        assert!(error.contains("unknown field `stray`"), "{source}: {error}");
    }
}

#[test]
fn input_asset_envelope_and_generator_namespace_are_accepted() {
    InputConfig::from_asset_toml(
        "type = \"acacia.input.inputactionmap\"\nnamespace = \"Demo.Input\"\n\
         [maps.Gameplay.actions.Jump]\ntype = \"Button\"\n",
    )
    .unwrap();
}
