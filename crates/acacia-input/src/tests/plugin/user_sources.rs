#[test]
fn connected_second_pad_is_considered_after_processors() {
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
path = "Gamepad/LeftStick"
processors = ["StickDeadzone(0.1, 1.0)"]
"#,
    )
    .unwrap();
    let mut input = crate::tests::resource_from_asset(&asset).unwrap();
    let movement = input.action_maps.maps["Gameplay"].actions["Move"].action_id;
    let mut provider = MockProvider::with_devices(vec![
        InputDeviceDescription {
            id: InputDeviceId(10),
            layout: "Gamepad".into(),
            name: "First pad".into(),
            platform_user: None,
            controls: Vec::new(),
        },
        InputDeviceDescription {
            id: InputDeviceId(11),
            layout: "Gamepad".into(),
            name: "Second pad".into(),
            platform_user: None,
            controls: Vec::new(),
        },
    ]);
    for (device, value) in [(10, 0.05), (11, 0.75)] {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(device),
            control_path: "Gamepad/LeftStickX".into(),
            value: InputValue::Axis(value),
        });
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    let value = input.primary().intent_log.current_value(movement);
    assert!(
        matches!(value, InputValue::Vector2(Vector2 { x, y }) if x > 0.5 && y == 0.0),
        "{value:?}"
    );
}

#[test]
fn releasing_one_keyboard_does_not_release_another_keyboard() {
    let mut input = InputState::new();
    let mut provider = MockProvider::with_devices(
        [30, 31]
            .into_iter()
            .map(|id| InputDeviceDescription {
                id: InputDeviceId(id),
                layout: "Keyboard".into(),
                name: "Test keyboard".into(),
                platform_user: None,
                controls: Vec::new(),
            })
            .collect(),
    );
    for (device, pressed) in [(30, true), (31, true), (30, false)] {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(device),
            control_path: "Keyboard/Space".into(),
            value: InputValue::Button(pressed),
        });
    }
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    assert!(input.raw_state.keyboard.is_held(space));
    assert!(input.raw_state.keyboard.is_down(space));
    assert!(!input.raw_state.keyboard.is_up(space));
}

#[test]
fn disconnected_device_releases_its_global_raw_contribution() {
    let mut input = InputState::new();
    let mut provider = MockProvider::with_devices(vec![InputDeviceDescription {
        id: InputDeviceId(30),
        layout: "Keyboard".into(),
        name: "Test keyboard".into(),
        platform_user: None,
        controls: Vec::new(),
    }]);
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(30),
        control_path: "Keyboard/Space".into(),
        value: InputValue::Button(true),
    });
    input.set_provider(Box::new(provider));
    input.poll_tick(0.125).unwrap();
    let space = ControlId(input.interner.lookup("Keyboard/Space").unwrap());
    assert!(input.raw_state.keyboard.is_held(space));
    input.set_provider(Box::new(MockProvider::with_devices(Vec::new())));
    input.poll_tick(0.125).unwrap();
    assert!(!input.raw_state.keyboard.is_held(space));
    assert!(input.raw_state.keyboard.is_up(space));
}
