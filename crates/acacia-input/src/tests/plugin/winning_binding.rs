fn move_resource() -> InputState {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
path = "XRController/Left/Thumbstick"
processors = ["StickDeadzone(0.2, 1.0)"]
[[maps.Gameplay.actions.Move.bindings]]
composite = "Directions"
parts = { up = "Keyboard/KeyW", down = "Keyboard/KeyS", left = "Keyboard/KeyA", right = "Keyboard/KeyD" }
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
        .expect("input context should fit");
    input
}

#[test]
fn stick_drift_inside_deadzone_does_not_mask_keyboard() {
    let mut input = move_resource();
    poll_button_events(
        &mut input,
        vec![
            make_event(
                "XRController/Left/Thumbstick",
                InputValue::Vector2(Vector2::new(0.05, 0.0)),
            ),
            make_event("Keyboard/KeyW", InputValue::Button(true)),
        ],
    );
    let action = input.action_maps.action_id("Gameplay/Move").unwrap();
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.0, 1.0))
    );
}

#[test]
fn larger_processed_magnitude_wins_over_an_earlier_binding() {
    let mut input = move_resource();
    poll_button_events(
        &mut input,
        vec![
            make_event(
                "XRController/Left/Thumbstick",
                InputValue::Vector2(Vector2::new(0.8, 0.0)),
            ),
            make_event("Keyboard/KeyW", InputValue::Button(true)),
        ],
    );
    let action = input.action_maps.action_id("Gameplay/Move").unwrap();
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.0, 1.0))
    );
}

#[test]
fn equal_processed_magnitudes_keep_binding_order() {
    let mut input = move_resource();
    let action = input.action_maps.action_id("Gameplay/Move").unwrap();
    input
        .action_maps
        .maps
        .get_mut("Gameplay")
        .unwrap()
        .bindings
        .get_mut(&action)
        .unwrap()[1]
        .processors
        .push(crate::processor::Processor::Scale(0.75));
    poll_button_events(
        &mut input,
        vec![
            make_event(
                "XRController/Left/Thumbstick",
                InputValue::Vector2(Vector2::new(0.8, 0.0)),
            ),
            make_event("Keyboard/KeyW", InputValue::Button(true)),
        ],
    );
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(0.75, 0.0))
    );
}
