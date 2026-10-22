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
    let bytes = acacia_binary::binary_value::encode(&acacia_binary::Value::Table(root));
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
fn asset_schemes_table_is_a_config_error_naming_project_settings() {
    let error = InputConfig::from_asset_toml("[schemes.Gamepad]\ndevices=[\"Gamepad\"]\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("project settings"), "{error}");
}

#[test]
fn removed_default_scheme_reports_the_project_default_flag() {
    let error = InputConfig::from_toml("[input]\ndefault_scheme=\"KeyboardMouse\"\n")
        .unwrap_err()
        .to_string();
    assert!(error.contains("default = true"), "{error}");
}
