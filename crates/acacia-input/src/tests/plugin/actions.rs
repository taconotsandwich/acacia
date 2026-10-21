#[test]
fn action_event_emitted_on_press() {
    let mut res = setup_action_event_resource();
    let jump_id = ActionId(res.interner.lookup("Gameplay/Jump").unwrap());

    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", ActionValue::Bool(true))],
    );

    assert!(
        !res.pending_action_events.is_empty(),
        "Should emit at least one ActionEvent on press"
    );
    let evt = res
        .pending_action_events
        .iter()
        .find(|e| e.action_id == jump_id)
        .expect("Should have an ActionEvent for Jump");
    assert_eq!(evt.phase, crate::types::ActionPhase::Started);
    assert_eq!(evt.value, ActionValue::Bool(true));
    assert_eq!(evt.frame, res.frame);
}

#[test]
fn resolve_current_raw_state_resolves_virtual_raw_actions() {
    let mut res = setup_action_event_resource();
    let jump_id = ActionId(res.interner.lookup("Gameplay/Jump").unwrap());

    res.raw_state.begin_frame();
    process_raw_event(
        &make_event("Keyboard/Space", ActionValue::Bool(true)),
        &mut res.raw_state,
        &mut res.interner,
    );
    res.resolve_current_raw_state(1.0 / 60.0);

    assert!(res.intent_log.is_pressed(jump_id, None));
    assert!(res
        .intent_log
        .was_pressed_this_frame(jump_id, res.frame, None));
    assert!(res.pending_action_events.iter().any(
        |event| event.action_id == jump_id && event.phase == crate::types::ActionPhase::Started
    ));

    res.raw_state.begin_frame();
    res.resolve_current_raw_state(1.0 / 60.0);

    assert!(res.intent_log.is_pressed(jump_id, None));
    assert!(
        !res.intent_log
            .was_pressed_this_frame(jump_id, res.frame, None),
        "holding a virtual key must not repeat a Started edge"
    );
}

#[test]
fn action_event_emitted_on_release() {
    let mut res = setup_action_event_resource();
    let jump_id = ActionId(res.interner.lookup("Gameplay/Jump").unwrap());

    // Press
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", ActionValue::Bool(true))],
    );

    // Release
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", ActionValue::Bool(false))],
    );

    let evt = res
        .pending_action_events
        .iter()
        .find(|e| e.action_id == jump_id)
        .expect("Should have an ActionEvent for Jump on release");
    assert_eq!(evt.phase, crate::types::ActionPhase::Canceled);
    assert_eq!(evt.value, ActionValue::Bool(false));
}

#[test]
fn action_event_performed_on_hold() {
    let mut res = setup_action_event_resource();
    let jump_id = ActionId(res.interner.lookup("Gameplay/Jump").unwrap());

    // Press
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", ActionValue::Bool(true))],
    );
    assert_eq!(
        res.pending_action_events
            .iter()
            .find(|e| e.action_id == jump_id)
            .unwrap()
            .phase,
        crate::types::ActionPhase::Started
    );

    // Hold (no new events, key stays held)
    tick_resource(&mut res, vec![]);
    let evt = res
        .pending_action_events
        .iter()
        .find(|e| e.action_id == jump_id)
        .expect("Should emit Performed on hold frame");
    assert_eq!(evt.phase, crate::types::ActionPhase::Performed);
}

#[test]
fn action_events_empty_on_idle_frame() {
    let mut res = setup_action_event_resource();

    tick_resource(&mut res, vec![]);

    assert!(
        res.pending_action_events.is_empty(),
        "No ActionEvents should be emitted on an idle frame with no input"
    );
}

#[test]
fn action_events_cleared_between_frames() {
    let mut res = setup_action_event_resource();

    // Press to generate events
    tick_resource(
        &mut res,
        vec![make_event("Keyboard/Space", ActionValue::Bool(true))],
    );
    assert!(
        !res.pending_action_events.is_empty(),
        "Should have events after press"
    );

    // Next frame with no new input still has Performed (key held)
    tick_resource(&mut res, vec![]);
    // Verify the events from this frame are only for this frame, not carryover
    for evt in &res.pending_action_events {
        assert_eq!(
            evt.frame, res.frame,
            "All events should belong to the current frame"
        );
    }
}

#[test]
fn pending_action_events_initialized_empty() {
    let res = InputResource::new();
    assert!(res.pending_action_events.is_empty());

    let toml_str = r#"
[input]
log_capacity = 16

[input.maps.Test.actions.Fire]
type = "Button"

[[input.maps.Test.actions.Fire.bindings]]
path = "Keyboard/Space"
"#;
    let config = crate::config::InputConfig::from_toml(toml_str).unwrap();
    let res2 = InputResource::with_config(&config).unwrap();
    assert!(res2.pending_action_events.is_empty());
}

#[test]
fn process_raw_event_routes_multi_gamepad() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    let event_a = RawInputEvent {
        device_id: DeviceId(10),
        control_path: "Gamepad/South".to_string(),
        value: ActionValue::Bool(true),
    };
    let event_b = RawInputEvent {
        device_id: DeviceId(20),
        control_path: "Gamepad/East".to_string(),
        value: ActionValue::Bool(true),
    };

    process_raw_event(&event_a, &mut raw, &mut interner);
    process_raw_event(&event_b, &mut raw, &mut interner);

    assert_eq!(raw.gamepads.len(), 2);
    assert_eq!(raw.gamepads[0].device_id, DeviceId(10));
    assert_eq!(raw.gamepads[1].device_id, DeviceId(20));
}

#[test]
fn process_raw_event_routes_touch_radius() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("TouchScreen/Finger0/Radius", ActionValue::Axis(5.0)),
        &mut raw,
        &mut interner,
    );

    assert!((raw.touch.fingers[0].radius - 5.0).abs() < 1e-6);
}

#[test]
fn rebind_wired_into_poll_tick() {
    let mut res = InputResource::new();
    let mut mock = crate::provider::MockProvider::with_keyboard_and_mouse();
    mock.enqueue(RawInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/Space".to_string(),
        value: ActionValue::Bool(true),
    });
    res.set_provider(Box::new(mock));
    res.rebind.start(
        crate::rebind::RebindRequest {
            action_id: ActionId(1),
            expected_type: crate::types::ControlBindingKind::Button,
            cancel_path: None,
            timeout_secs: 5.0,
        },
        res.time,
    );
    res.poll_tick(1.0 / 60.0)
        .expect("valid rebind input should poll");
    assert_eq!(
        res.last_rebind_status,
        Some(crate::rebind::RebindStatus::Completed {
            path: "Keyboard/Space".to_string(),
        })
    );
}

#[test]
fn touch_simulation_mirrors_mouse_click() {
    let mut res = InputResource::new();
    res.simulate_touch = true;
    let mut mock = crate::provider::MockProvider::with_keyboard_and_mouse();
    mock.enqueue(RawInputEvent {
        device_id: DeviceId(1),
        control_path: "Mouse/LeftButton".to_string(),
        value: ActionValue::Bool(true),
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
    mock.enqueue(RawInputEvent {
        device_id: DeviceId(1),
        control_path: "Mouse/Left".to_string(),
        value: ActionValue::Bool(true),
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
