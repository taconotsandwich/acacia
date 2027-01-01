fn u9_mixed_provider(with_pad: bool, events: &[(u32, &str, bool)]) -> MockProvider {
    let mut devices = vec![InputDeviceDescription {
        id: InputDeviceId(0),
        layout: "Keyboard".into(),
        name: "Test keyboard".into(),
        platform_user: None,
        controls: Vec::new(),
    }];
    if with_pad {
        devices.push(InputDeviceDescription {
            id: InputDeviceId(10),
            layout: "Gamepad".into(),
            name: "Test pad".into(),
            platform_user: None,
            controls: Vec::new(),
        });
    }
    let mut provider = MockProvider::with_devices(devices);
    for (device, path, held) in events {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(*device),
            control_path: (*path).to_owned().into(),
            value: InputValue::Button(*held),
        });
    }
    provider
}

fn u9_mixed_app(toggle: bool, block_pad: bool) -> (App, ActionId) {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default = true
[maps.Gameplay.actions.Move]
type = "Vector2"
[[maps.Gameplay.actions.Move.bindings]]
composite = "Directions"
parts = { up="Keyboard/KeyW", down="Keyboard/KeyS", left="Keyboard/KeyA", right="Gamepad/South" }
[maps.Menu.actions.Submit]
type = "Button"
[[maps.Menu.actions.Submit.bindings]]
path = "Gamepad/South"
"#,
    );
    let movement = input.action_maps.action_id("Gameplay/Move").unwrap();
    if toggle {
        input
            .primary_mut()
            .accessibility
            .set_mode(movement, crate::AccessibilityMode::Toggle);
    }
    if block_pad {
        input
            .primary_mut()
            .context_stack
            .push(crate::InputContextDescriptor {
                name: "Menu".into(),
                map: "Menu".into(),
                priority: 10,
                blocking: crate::InputBlocking::BoundControls,
            })
            .unwrap();
    }
    input.set_provider(Box::new(u9_mixed_provider(true, &[])));
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(U9ActionReads::default());
    app.add_system(Phase::Update, u9_first_reader);
    app.add_system(Phase::Update, u9_second_reader);
    (app, movement)
}

fn u9_mixed_queue(app: &mut App, with_pad: bool, events: &[(u32, &str, bool)]) {
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_provider(Box::new(u9_mixed_provider(with_pad, events)));
}

#[test]
fn blocked_composite_parts_do_not_claim_the_remaining_parts_source() {
    let (mut app, movement) = u9_mixed_app(false, true);
    u9_mixed_queue(
        &mut app,
        true,
        &[(0, "Keyboard/KeyW", true), (10, "Gamepad/South", true)],
    );
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    let events = reads.first[0]
        .iter()
        .filter(|event| event.action == movement)
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 3);
    for event in events {
        assert_eq!(event.value, InputValue::Vector2(Vector2::new(0.0, 1.0)));
        assert_eq!(event.device, Some(InputDeviceId(0)));
    }
    assert_eq!(reads.second, reads.first);
}

#[test]
fn a_partial_retained_composite_uses_its_still_connected_source() {
    let (mut app, movement) = u9_mixed_app(true, false);
    u9_mixed_queue(
        &mut app,
        true,
        &[(0, "Keyboard/KeyW", true), (10, "Gamepad/South", true)],
    );
    app.update();
    u9_mixed_queue(
        &mut app,
        true,
        &[(0, "Keyboard/KeyW", false), (10, "Gamepad/South", false)],
    );
    app.update();
    u9_mixed_queue(&mut app, false, &[]);
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    let events = reads.first[2]
        .iter()
        .filter(|event| event.action == movement)
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event, crate::InputActionEvent::Actuated);
    assert_eq!(events[0].value, InputValue::Vector2(Vector2::new(0.0, 1.0)));
    assert_eq!(events[0].device, Some(InputDeviceId(0)));
    assert_eq!(reads.second, reads.first);
}

#[test]
fn a_released_composite_part_does_not_claim_the_still_held_parts_source() {
    let (mut app, movement) = u9_mixed_app(false, false);
    u9_mixed_queue(
        &mut app,
        true,
        &[(0, "Keyboard/KeyW", true), (10, "Gamepad/South", true)],
    );
    app.update();
    u9_mixed_queue(&mut app, true, &[(0, "Keyboard/KeyW", false)]);
    app.update();

    let reads = app.world.resource::<U9ActionReads>();
    let events = reads.first[1]
        .iter()
        .filter(|event| event.action == movement)
        .collect::<Vec<_>>();
    assert_eq!(events.len(), 1);
    assert_eq!(events[0].event, crate::InputActionEvent::Actuated);
    assert_eq!(events[0].value, InputValue::Vector2(Vector2::new(1.0, 0.0)));
    assert_eq!(events[0].device, Some(InputDeviceId(10)));
    assert_eq!(reads.second, reads.first);
}

#[test]
fn neutral_passthrough_composites_keep_the_changed_control_source() {
    let mut input = u4_resource(
        r#"
[maps.Gameplay]
default=true
[maps.Gameplay.actions.Point]
type="Vector2"
[[maps.Gameplay.actions.Point.bindings]]
composite="OneModifier"
parts={modifier="Keyboard/Shift",binding="Mouse/Position"}
"#,
    );
    let action = input
        .action_maps
        .maps
        .get_mut("Gameplay")
        .unwrap()
        .actions
        .get_mut("Point")
        .unwrap();
    action.action_type = crate::ActionType::PassThrough;
    let mut provider = MockProvider::with_keyboard_and_mouse();
    for (device, path, value) in [
        (0, "Keyboard/Shift", InputValue::Button(true)),
        (1, "Mouse/Position", InputValue::Vector2(Vector2::new(3.0, 4.0))),
    ] {
        provider.enqueue(QueuedInputEvent {
            device_id: InputDeviceId(device),
            control_path: path.into(),
            value,
        });
    }
    input.set_provider(Box::new(provider));
    let mut app = App::new();
    app.add_plugins(acacia_app::MinimalPlugins);
    app.add_resource(input.into_input());
    app.add_plugin(InputPlugin);
    app.add_resource(U9ActionReads::default());
    app.add_system(Phase::Update, u9_first_reader);
    app.add_system(Phase::Update, u9_second_reader);
    app.update();
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(1),
        control_path: "Mouse/Position".into(),
        value: InputValue::Vector2(Vector2::ZERO),
    });
    InputState::of_mut(&mut app.world.resource_mut::<Input>())
        .set_provider(Box::new(provider));
    app.update();
    let reads = app.world.resource::<U9ActionReads>();
    assert_eq!(reads.first[1].len(), 1);
    assert_eq!(reads.first[1][0].event, crate::InputActionEvent::Performed);
    assert_eq!(reads.first[1][0].value, InputValue::Vector2(Vector2::ZERO));
    assert_eq!(reads.first[1][0].device, Some(InputDeviceId(1)));
    assert_eq!(reads.second, reads.first);
}
