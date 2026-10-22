#[test]
fn settings_maps_table_is_a_config_error_naming_input_assets() {
    for source in ["[input.maps]", "[input.maps.Empty]"] {
        let error = crate::config::InputConfig::from_toml(source)
            .expect_err("settings maps must be rejected")
            .to_string();
        assert!(error.contains("input assets"), "{error}");
    }
}

#[test]
fn typed_settings_reject_even_an_empty_maps_table() {
    use acacia_app::SettingsProvider;
    let table = acacia_binary::Table::from([(
        "input".into(),
        acacia_binary::Value::Table(acacia_binary::Table::from([(
            "maps".into(),
            acacia_binary::Value::Table(acacia_binary::Table::new()),
        )])),
    )]);
    let error = crate::InputSettings::from_settings_table(&table)
        .expect_err("settings maps must be rejected")
        .to_string();
    assert!(error.contains("input assets"), "{error}");
}

#[test]
fn runtime_config_cannot_install_asset_maps_as_settings() {
    let asset = crate::config::InputConfig::from_asset_toml(
        "[maps.Gameplay.actions.Jump]\ntype = \"Button\"",
    )
    .unwrap();
    let error = match InputResource::with_config(&asset) {
        Ok(_) => panic!("maps must load through the input asset owner"),
        Err(error) => error.to_string(),
    };
    assert!(error.contains("input assets"), "{error}");
}

#[test]
fn project_accessibility_resolves_after_asset_maps_load() {
    let project = crate::config::InputConfig::from_toml(
        r#"
[input.accessibility.overrides.Gameplay.Jump]
mode = "Toggle"
"#,
    )
    .unwrap();
    let mut input = InputResource::with_config(&project).unwrap();
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
id = "hero.controls"
[maps.Gameplay.actions.Jump]
id = "hero.jump"
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    let prepared = input.prepare_asset_maps("gameplay", &asset).unwrap();
    input.apply_prepared_asset_maps(prepared);
    let action = input.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    assert_eq!(action, crate::ActionId::from_key("hero.jump"));
    assert_eq!(
        input.primary().accessibility.get_mode(action),
        crate::AccessibilityMode::Toggle
    );
    input
        .primary_mut()
        .accessibility
        .set_mode(action, crate::AccessibilityMode::AutoRepeat);
    let other =
        crate::config::InputConfig::from_asset_toml("[maps.Menu.actions.Back]\ntype = \"Button\"")
            .unwrap();
    let prepared = input.prepare_asset_maps("menu", &other).unwrap();
    input.apply_prepared_asset_maps(prepared);
    assert_eq!(
        input.primary().accessibility.get_mode(action),
        crate::AccessibilityMode::AutoRepeat
    );
    input.primary_mut().accessibility.reset_mode(action);
    assert_eq!(
        input.primary().accessibility.get_mode(action),
        crate::AccessibilityMode::Toggle
    );
    input.reload_config(&project).unwrap();
    assert_eq!(
        input.primary().accessibility.get_mode(action),
        crate::AccessibilityMode::Toggle
    );
    assert_eq!(input.action_maps.maps.len(), 2);
}
