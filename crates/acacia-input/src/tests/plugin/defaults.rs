fn default_map_resource(default: bool) -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(&format!(
        r#"
[maps.Gameplay]
default = {default}
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
[maps.Menu]
"#
    ))
    .unwrap();
    crate::tests::resource_from_asset(&config).unwrap()
}

#[test]
fn default_map_resolves_with_an_empty_context_stack() {
    let mut input = default_map_resource(true);
    let action = input.action_maps.action_id("Gameplay/Jump").unwrap();
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(action));
    assert_eq!(
        button_phases(&input),
        vec![crate::ActionPhase::Started, crate::ActionPhase::Performed]
    );
}

#[test]
fn maps_without_the_default_flag_stay_inactive() {
    let mut input = default_map_resource(false);
    let action = input.action_maps.action_id("Gameplay/Jump").unwrap();
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(!input.primary().intent_log.is_pressed(action));
    assert!(input.primary().pending_action_events.is_empty());
}

#[test]
fn all_blocking_context_suppresses_default_maps_until_popped() {
    let mut input = default_map_resource(true);
    let action = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let menu = input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 0,
            map: "Menu".into(),
            blocking: crate::InputBlocking::All,
        })
        .expect("input context should fit");
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(!input.primary().intent_log.is_pressed(action));
    input.primary_mut().context_stack.pop(menu.id).unwrap();
    input.drive_keyboard_held::<&str>(&[]);
    input.resolve_current_raw_state(0.125);
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert!(input.primary().intent_log.is_pressed(action));
}

#[test]
fn bound_context_masks_shared_controls_before_default_maps_resolve() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Jump]
type = "Button"
[[maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"
[maps.Gameplay.actions.Dash]
type = "Button"
[[maps.Gameplay.actions.Dash.bindings]]
path = "Keyboard/Enter"
[maps.Menu.actions.Confirm]
type = "Button"
[[maps.Menu.actions.Confirm.bindings]]
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 0,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .unwrap();
    let jump = input.action_maps.action_id("Gameplay/Jump").unwrap();
    let dash = input.action_maps.action_id("Gameplay/Dash").unwrap();
    let confirm = input.action_maps.action_id("Menu/Confirm").unwrap();
    poll_button_events(
        &mut input,
        vec![
            make_event("Keyboard/Space", InputValue::Button(true)),
            make_event("Keyboard/Enter", InputValue::Button(true)),
        ],
    );
    assert!(!input.primary().intent_log.is_pressed(jump));
    assert!(input.primary().intent_log.is_pressed(dash));
    assert!(input.primary().intent_log.is_pressed(confirm));
}

#[test]
fn an_explicit_context_resolves_its_default_map_only_once() {
    let mut input = default_map_resource(true);
    input
        .action_maps
        .maps
        .get_mut("Gameplay")
        .unwrap()
        .actions
        .get_mut("Jump")
        .unwrap()
        .action_type = crate::ActionType::PassThrough;
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .unwrap();
    input.drive_keyboard_held(&["Space"]);
    input.resolve_current_raw_state(0.125);
    assert_eq!(button_phases(&input), vec![ActionPhase::Performed]);
}
