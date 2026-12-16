#[test]
fn action_event_emitted_on_press() {
    let mut res = setup_action_event_resource();
    let jump_id = res.action_maps.action_id("Gameplay/Jump").unwrap();

    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", InputValue::Bool(true))],
    );

    assert!(
        !res.primary().pending_action_events.is_empty(),
        "Should emit at least one ActionEvent on press"
    );
    let evt = res
        .primary()
        .pending_action_events
        .iter()
        .find(|e| e.action_id == jump_id)
        .expect("Should have an ActionEvent for Jump");
    assert_eq!(evt.phase, crate::types::ActionPhase::Started);
    assert_eq!(evt.value, InputValue::Bool(true));
    assert_eq!(evt.frame, res.frame);
}

#[test]
fn resolve_current_raw_state_resolves_virtual_raw_actions() {
    let mut res = setup_action_event_resource();
    let jump_id = res.action_maps.action_id("Gameplay/Jump").unwrap();

    res.drive_keyboard_held(&["Space"]);
    res.resolve_current_raw_state(1.0 / 60.0);

    assert!(res.primary().intent_log.is_pressed(jump_id));
    assert!(res
        .primary()
        .intent_log
        .was_pressed_this_frame(jump_id, res.frame));
    assert!(res.primary().pending_action_events.iter().any(
        |event| event.action_id == jump_id && event.phase == crate::types::ActionPhase::Started
    ));

    res.raw_state.begin_frame();
    res.resolve_current_raw_state(1.0 / 60.0);

    assert!(res.primary().intent_log.is_pressed(jump_id));
    assert!(
        !res.primary()
            .intent_log
            .was_pressed_this_frame(jump_id, res.frame),
        "holding a virtual key must not repeat a Started edge"
    );
}

#[test]
fn action_event_emitted_on_release() {
    let mut res = setup_action_event_resource();
    let jump_id = res.action_maps.action_id("Gameplay/Jump").unwrap();

    // Press
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", InputValue::Bool(true))],
    );

    // Release
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", InputValue::Bool(false))],
    );

    let evt = res
        .primary()
        .pending_action_events
        .iter()
        .find(|e| e.action_id == jump_id)
        .expect("Should have an ActionEvent for Jump on release");
    assert_eq!(evt.phase, crate::types::ActionPhase::Canceled);
    assert_eq!(evt.value, InputValue::Bool(false));
}

#[test]
fn held_action_does_not_repeat_performed() {
    let mut res = setup_action_event_resource();
    let jump_id = res.action_maps.action_id("Gameplay/Jump").unwrap();
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", InputValue::Bool(true))],
    );
    assert!(res
        .primary()
        .intent_log
        .was_performed_this_frame(jump_id, res.frame));
    tick_resource(&mut res, vec![]);
    assert!(res.primary().pending_action_events.is_empty());
    assert!(!res
        .primary()
        .intent_log
        .was_performed_this_frame(jump_id, res.frame));
    assert!(res.primary().intent_log.is_pressed(jump_id));
}

#[test]
fn action_events_empty_on_idle_frame() {
    let mut res = setup_action_event_resource();

    tick_resource(&mut res, vec![]);

    assert!(
        res.primary().pending_action_events.is_empty(),
        "No ActionEvents should be emitted on an idle frame with no input"
    );
}

#[test]
fn action_events_cleared_between_frames() {
    let mut res = setup_action_event_resource();

    // Press to generate events
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", InputValue::Bool(true))],
    );
    assert!(
        !res.primary().pending_action_events.is_empty(),
        "Should have events after press"
    );

    tick_resource(&mut res, vec![]);
    assert!(res.primary().pending_action_events.is_empty());
}

#[test]
fn pending_action_events_initialized_empty() {
    let res = InputResource::new();
    assert!(res.primary().pending_action_events.is_empty());

    let toml_str = r#"

log_capacity = 16

[maps.Test.actions.Fire]
type = "Button"

[[maps.Test.actions.Fire.bindings]]
path = "Keyboard/Space"
"#;
    let config = crate::config::InputConfig::from_asset_toml(toml_str).unwrap();
    let res2 = crate::tests::resource_from_asset(&config).unwrap();
    assert!(res2.primary().pending_action_events.is_empty());
}

#[test]
fn process_raw_event_routes_multi_gamepad() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    let event_a = QueuedInputEvent {
        device_id: InputDeviceId(10),
        control_path: "Gamepad/South".into(),
        value: InputValue::Bool(true),
    };
    let event_b = QueuedInputEvent {
        device_id: InputDeviceId(20),
        control_path: "Gamepad/East".into(),
        value: InputValue::Bool(true),
    };

    process_raw_event(&event_a.intern(&mut interner), &mut raw, &interner);
    process_raw_event(&event_b.intern(&mut interner), &mut raw, &interner);

    assert_eq!(raw.gamepads.len(), 2);
    assert_eq!(raw.gamepads[0].device_id, InputDeviceId(10));
    assert_eq!(raw.gamepads[1].device_id, InputDeviceId(20));
}

#[test]
fn process_raw_event_routes_touch_radius() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(&make_event("TouchScreen/Finger0/Radius", InputValue::Axis(5.0)).intern(&mut interner), &mut raw, &interner);

    assert!((raw.touch.fingers[0].radius - 5.0).abs() < 1e-6);
}

#[test]
fn rebind_wired_into_poll_tick() {
    let mut res = u5_resource();
    let jump = res.action_maps.maps["Gameplay"].actions["Jump"].action_id;
    let slot = res
        .binding_slot(
            res.primary_user(),
            jump,
            "",
            0,
            crate::InputCompositePart::None,
        )
        .unwrap();
    let handle = res
        .start_rebind(
            &slot,
            crate::InputRebindOptions {
                conflicts: crate::InputConflictPolicy::Allow,
                ..Default::default()
            },
        )
        .unwrap();
    poll_button_events(
        &mut res,
        vec![make_event("Keyboard/Enter", InputValue::Bool(true))],
    );
    assert_eq!(
        res.rebind_status(handle),
        Some(&crate::rebind::InputRebindStatus::Completed {
            path: "Keyboard/Enter".into()
        })
    );
    assert_eq!(res.binding_path(&slot).unwrap(), "Keyboard/Enter");
}

#[test]
fn touch_simulation_mirrors_mouse_click() {
    let mut res = InputResource::new();
    res.simulate_touch = true;
    let mut mock = crate::provider::MockProvider::with_keyboard_and_mouse();
    mock.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(1),
        control_path: "Mouse/LeftButton".into(),
        value: InputValue::Bool(true),
    });
    res.set_provider(Box::new(mock));
    res.poll_tick(1.0 / 60.0)
        .expect("valid mouse input should poll");
    assert!(matches!(
        res.raw_state.touch.fingers[0].phase,
        crate::raw::touch::TouchPhase::Began
    ));
}

#[test]
fn touch_simulation_rejects_mouse_left_alias() {
    let mut res = InputResource::new();
    res.simulate_touch = true;
    let mut mock = crate::provider::MockProvider::with_keyboard_and_mouse();
    mock.enqueue(QueuedInputEvent {
        device_id: InputDeviceId(1),
        control_path: "Mouse/Left".into(),
        value: InputValue::Bool(true),
    });
    res.set_provider(Box::new(mock));
    res.poll_tick(1.0 / 60.0)
        .expect("valid mouse alias input should poll");
    assert!(matches!(
        res.raw_state.touch.fingers[0].phase,
        crate::raw::touch::TouchPhase::None
    ));
}

#[test]
fn device_connected_event_emitted_on_new_device() {
    let mut res = InputResource::new();
    let mock = crate::provider::MockProvider::with_keyboard_and_mouse();
    res.set_provider(Box::new(mock));
    res.poll_tick(1.0 / 60.0)
        .expect("valid device state should poll");
    assert_eq!(res.pending_device_connected.len(), 2);
    // Second tick: no new devices
    let mock2 = crate::provider::MockProvider::with_keyboard_and_mouse();
    res.set_provider(Box::new(mock2));
    res.poll_tick(1.0 / 60.0)
        .expect("valid device state should poll");
    assert_eq!(res.pending_device_connected.len(), 0);
}
