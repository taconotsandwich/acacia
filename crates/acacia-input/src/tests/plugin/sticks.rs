#[test]
fn left_stick_path_drives_a_vector2_action() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
path = "Gamepad/LeftStick"
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&config).unwrap();
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Gameplay".into(),
            priority: 0,
            map: "Gameplay".into(),
            blocking: crate::InputBlocking::None,
        })
        .expect("input context should fit");
    poll_button_events(
        &mut input,
        vec![
            make_event("Gamepad/LeftStickX", InputValue::Axis(0.25)),
            make_event("Gamepad/LeftStickY", InputValue::Axis(-0.75)),
        ],
    );
    assert_eq!(
        input.primary().intent_log.current_value(movement),
        InputValue::Vector2(Vector2::new(0.25, -0.75))
    );
}

fn stick_blocking_resource(upper_path: &str, lower_path: &str, lower_type: &str) -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(&format!(
        r#"
[maps.Gameplay.actions.Move]
type = "{lower_type}"
[[maps.Gameplay.actions.Move.bindings]]
path = "{lower_path}"
[maps.Menu.actions.Navigate]
type = "PassThrough"
[[maps.Menu.actions.Navigate.bindings]]
path = "{upper_path}"
"#
    ))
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
    input
}

fn push_stick_blocker(input: &mut InputState) {
    input
        .primary_mut()
        .context_stack
        .push(crate::InputContextDescriptor {
            name: "Menu".into(),
            priority: 1,
            map: "Menu".into(),
            blocking: crate::InputBlocking::BoundControls,
        })
        .unwrap();
}

#[test]
fn right_stick_path_drives_a_vector2_action() {
    let mut input = stick_blocking_resource("Keyboard/Enter", "Gamepad/RightStick", "Vector2");
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    poll_button_events(
        &mut input,
        vec![
            make_event("Gamepad/RightStickX", InputValue::Axis(-0.5)),
            make_event("Gamepad/RightStickY", InputValue::Axis(0.25)),
        ],
    );
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(-0.5, 0.25))
    );
}

#[test]
fn blocking_one_stick_axis_preserves_the_other_vector_component() {
    let mut input = stick_blocking_resource("Gamepad/LeftStickX", "Gamepad/LeftStick", "Vector2");
    push_stick_blocker(&mut input);
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    poll_button_events(
        &mut input,
        vec![
            make_event("Gamepad/LeftStickX", InputValue::Axis(0.25)),
            make_event("Gamepad/LeftStickY", InputValue::Axis(-0.75)),
        ],
    );
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.0, -0.75))
    );
}

#[test]
fn blocking_the_stick_vector_also_blocks_its_scalar_axes() {
    let mut input = stick_blocking_resource("Gamepad/LeftStick", "Gamepad/LeftStickX", "Axis");
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    poll_button_events(
        &mut input,
        vec![make_event("Gamepad/LeftStickX", InputValue::Axis(0.25))],
    );
    assert!(input.primary().intent_log.is_pressed(action));
    push_stick_blocker(&mut input);
    poll_button_events(&mut input, vec![]);
    assert!(!input.primary().intent_log.is_pressed(action));
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Axis(0.0)
    );
    assert_eq!(
        input
            .primary()
            .pending_action_events
            .iter()
            .filter(|event| event.action_id == action)
            .map(|event| event.phase)
            .collect::<Vec<_>>(),
        vec![ActionPhase::Canceled]
    );
}

#[test]
fn blocking_an_axis_preserves_the_other_component_of_a_stick_latch() {
    let mut input = stick_blocking_resource("Gamepad/LeftStickX", "Gamepad/LeftStick", "Vector2");
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    input
        .primary_mut()
        .accessibility
        .set_mode(action, crate::AccessibilityMode::Toggle);
    poll_button_events(
        &mut input,
        vec![
            make_event("Gamepad/LeftStickX", InputValue::Axis(0.25)),
            make_event("Gamepad/LeftStickY", InputValue::Axis(-0.75)),
        ],
    );
    poll_button_events(
        &mut input,
        vec![
            make_event("Gamepad/LeftStickX", InputValue::Axis(0.0)),
            make_event("Gamepad/LeftStickY", InputValue::Axis(0.0)),
        ],
    );
    push_stick_blocker(&mut input);
    poll_button_events(&mut input, vec![]);
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.0, -0.75))
    );
    assert!(input.primary().intent_log.is_pressed(action));
}
