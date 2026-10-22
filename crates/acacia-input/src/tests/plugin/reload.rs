fn install_reload_asset(input: &mut InputResource, id: &str, map: &str) {
    let config = crate::config::InputConfig::from_asset_toml(&format!(
        r#"
[maps.{map}.actions.Use]
type = "Button"
[[maps.{map}.actions.Use.bindings]]
path = "Keyboard/Space"
"#
    ))
    .unwrap();
    let prepared = input.prepare_asset_maps(id, &config).unwrap();
    input.apply_prepared_asset_maps(prepared);
}

#[test]
fn settings_reload_keeps_merged_asset_maps() {
    let mut input = InputResource::new();
    install_reload_asset(&mut input, "gameplay", "Gameplay");
    install_reload_asset(&mut input, "menu", "Menu");
    let settings = crate::config::InputConfig::from_toml("[input]\nlog_capacity = 48\n").unwrap();
    input.reload_config(&settings).unwrap();
    assert!(input.action_maps.maps.contains_key("Gameplay"));
    assert!(input.action_maps.maps.contains_key("Menu"));
    install_reload_asset(&mut input, "gameplay", "Movement");
    assert_eq!(input.action_maps.maps.len(), 2);
    assert!(!input.action_maps.maps.contains_key("Gameplay"));
    assert!(input.action_maps.maps.contains_key("Movement"));
    assert!(input.action_maps.maps.contains_key("Menu"));
}

#[test]
fn settings_reload_clears_hold_progress() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Hold]
type = "Button"
[[maps.Gameplay.actions.Hold.bindings]]
path = "Keyboard/Space"
interaction = "Hold(0.5)"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .unwrap();
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    input.resolve_current_raw_state(0.375);
    input
        .reload_config(&crate::config::InputConfig::from_toml("[input]").unwrap())
        .unwrap();
    input.resolve_current_raw_state(0.25);
    assert!(!button_phases(&input).contains(&ActionPhase::Performed));
    input.resolve_current_raw_state(0.25);
    assert!(!button_phases(&input).contains(&ActionPhase::Performed));
    input.resolve_current_raw_state(0.25);
    assert_eq!(button_phases(&input), vec![ActionPhase::Performed]);
}

#[test]
fn settings_reload_discards_old_action_events_and_snapshot_history() {
    let mut input = button_resource("Keyboard/Space", "");
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.1);
    assert!(input.primary().last_snapshot().is_some());
    assert!(!input.primary().pending_action_events.is_empty());
    let config = crate::config::InputConfig::from_toml("[input]\n").unwrap();
    input.reload_config(&config).unwrap();
    assert!(input.primary().last_snapshot().is_none());
    assert!(input.primary().pending_action_events.is_empty());
    assert!(input.primary().interaction_states.is_empty());
}
