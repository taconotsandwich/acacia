#[test]
fn scale_by_delta_time_multiplies_by_the_frame_delta() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
path = "Mouse/Delta"
processors = ["ScaleByDeltaTime"]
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
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    for (delta, expected) in [(0.125, [1.0, 0.5]), (0.5, [4.0, 2.0]), (0.0, [0.0, 0.0])] {
        let mut provider = MockProvider::with_keyboard_and_mouse();
        provider.enqueue(make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(8.0, 4.0))));
        input.set_provider(Box::new(provider));
        input.poll_tick(delta).unwrap();
        assert_eq!(
            input.primary().intent_log.current_value(action),
            InputValue::Vector2(Vector2::from_array(expected))
        );
    }
}

#[test]
fn scale_by_delta_time_uses_real_delta_during_a_subframe_button_sample() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Aim]
type = "Button"
value = "Vector2"
[[maps.Gameplay.actions.Aim.bindings]]
composite = "OneModifier"
parts = { modifier = "Keyboard/Space", binding = "Mouse/Delta" }
processors = ["ScaleByDeltaTime"]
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
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(8.0, 4.0))));
    provider.enqueue(make_event("Keyboard/Space", InputValue::Button(true)));
    provider.enqueue(make_event("Keyboard/Space", InputValue::Button(false)));
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    let performed = input
        .primary()
        .pending_action_events
        .iter()
        .find(|event| event.phase == ActionPhase::Performed)
        .unwrap();
    assert_eq!(performed.value, InputValue::Vector2(Vector2::new(1.0, 0.5)));
}

#[test]
fn scale_by_delta_time_scales_passthrough_values() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Look]
type = "PassThrough"
[[maps.Gameplay.actions.Look.bindings]]
path = "Mouse/Delta"
processors = ["ScaleByDeltaTime"]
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
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(8.0, 4.0))));
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    assert_eq!(input.primary().pending_action_events.len(), 1);
    assert_eq!(
        input.primary().pending_action_events[0].value,
        InputValue::Vector2(Vector2::new(1.0, 0.5))
    );
}

#[test]
fn scale_by_delta_time_keeps_the_original_delta_of_a_latched_source() {
    let config = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
path = "Mouse/Delta"
processors = ["ScaleByDeltaTime"]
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
    let action = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    input
        .primary_mut()
        .accessibility
        .set_mode(action, crate::AccessibilityMode::Toggle);
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(8.0, 4.0))));
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(1.0, 0.5))
    );
    input.poll_tick(0.5).unwrap();
    assert_eq!(
        input.primary().intent_log.current_value(action),
        InputValue::Vector2(Vector2::new(1.0, 0.5))
    );
    assert!(input.primary().intent_log.is_pressed(action));
}
