fn scheme_resource() -> InputState {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input.schemes.KeyboardMouse]
requires = ["Keyboard", "Mouse"]
default = true
[input.schemes.Gamepad]
requires = ["Gamepad"]
[input.schemes.Touch]
requires = ["TouchScreen"]
"#,
    )
    .unwrap();
    let mut resource = InputState::with_config(&config).unwrap();
    let mut devices = crate::provider::MockProvider::with_keyboard_and_mouse()
        .devices()
        .to_vec();
    for (index, layout) in [(11, "Gamepad"), (12, "TouchScreen"), (13, "VRController")] {
        devices.push(crate::provider::InputDeviceDescription {
            id: InputDeviceId(index),
            layout: layout.into(),
            name: layout.into(),
            platform_user: None,
            controls: vec![],
        });
    }
    resource.set_provider(Box::new(crate::provider::MockProvider::with_devices(
        devices,
    )));
    resource
}

#[test]
fn scheme_auto_switch_keyboard_sets_active_scheme() {
    let mut res = scheme_resource();
    let events = vec![make_event("Keyboard/Space", InputValue::Button(true))];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(
        res.primary().active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
    assert_eq!(res.primary().pending_scheme_changes.len(), 1);
    assert_eq!(
        res.primary().pending_scheme_changes[0].current.name,
        "KeyboardMouse"
    );
    assert!(res.primary().pending_scheme_changes[0].previous == crate::mapping::ControlScheme::NONE);
}

#[test]
fn scheme_auto_switch_gamepad_sets_active_scheme() {
    let mut res = scheme_resource();
    let events = vec![make_event("Gamepad/South", InputValue::Button(true))];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.primary().active_scheme.as_deref(), Some("Gamepad"));
}

#[test]
fn scheme_auto_switch_uses_configured_provider_scheme() {
    let mut res = scheme_resource();
    res.set_scheme(res.primary_user(), "KeyboardMouse").unwrap();
    res.action_maps.schemes.push(crate::mapping::ControlScheme {
        name: "VR".to_string(),
        requires: vec!["VRController".to_string()],
        default: false,
    });

    let events = vec![make_event(
        "VRController/Left/Trigger",
        InputValue::Axis(1.0),
    )];
    detect_and_update_scheme(&events, &mut res);

    assert_eq!(res.primary().active_scheme.as_deref(), Some("VR"));
}

#[test]
fn scheme_auto_switch_no_change_emits_no_event() {
    let mut res = scheme_resource();
    res.primary_mut().active_scheme = Some("KeyboardMouse".to_string());
    let events = vec![make_event("Keyboard/KeyA", InputValue::Button(true))];
    detect_and_update_scheme(&events, &mut res);
    assert!(res.primary().pending_scheme_changes.is_empty());
}

#[test]
fn scheme_auto_switch_keyboard_overrides_gamepad_same_frame() {
    let mut res = scheme_resource();
    let events = vec![
        make_event("Gamepad/South", InputValue::Button(true)),
        make_event("Keyboard/Space", InputValue::Button(true)),
    ];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(
        res.primary().active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
}

#[test]
fn process_raw_event_routes_touch_position() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event(
            "TouchScreen/Finger0/Position",
            InputValue::Vector2(Vector2::new(100.0, 200.0)),
        ).intern(&mut interner), &mut raw, &interner);
    assert_eq!(raw.touch.fingers[0].position, [100.0, 200.0]);
}

#[test]
fn process_raw_event_routes_touch_delta() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event(
            "TouchScreen/Finger0/Delta",
            InputValue::Vector2(Vector2::new(5.0, -3.0)),
        ).intern(&mut interner), &mut raw, &interner);
    assert_eq!(raw.touch.fingers[0].delta, [5.0, -3.0]);
}

#[test]
fn process_raw_event_routes_touch_pressure() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event("TouchScreen/Finger0/Pressure", InputValue::Axis(0.8)).intern(&mut interner), &mut raw, &interner);
    assert!((raw.touch.fingers[0].pressure - 0.8).abs() < 1e-6);
}

#[test]
fn process_raw_event_routes_touch_phase_began() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)).intern(&mut interner), &mut raw, &interner);
    assert_eq!(
        raw.touch.fingers[0].phase,
        Some(crate::raw::touch::TouchPhase::Began)
    );
    assert_eq!(raw.touch.touch_count, 1);
}

#[test]
fn process_raw_event_routes_touch_phase_ended_decrements_count() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)).intern(&mut interner), &mut raw, &interner);
    assert_eq!(raw.touch.touch_count, 1);
    process_raw_event(&make_event("TouchScreen/Finger0/Phase", InputValue::Axis(4.0)).intern(&mut interner), &mut raw, &interner);
    assert_eq!(
        raw.touch.fingers[0].phase,
        Some(crate::raw::touch::TouchPhase::Ended)
    );
    assert_eq!(raw.touch.touch_count, 0);
}

#[test]
fn process_raw_event_routes_touch_second_finger() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event(
            "TouchScreen/Finger1/Position",
            InputValue::Vector2(Vector2::new(300.0, 400.0)),
        ).intern(&mut interner), &mut raw, &interner);
    assert_eq!(raw.touch.fingers[1].position, [300.0, 400.0]);
}

#[test]
fn process_raw_event_ignores_out_of_range_finger() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(&make_event(
            "TouchScreen/Finger99/Position",
            InputValue::Vector2(Vector2::new(1.0, 2.0)),
        ).intern(&mut interner), &mut raw, &interner);
    assert_eq!(raw.touch.touch_count, 0);
}

#[test]
fn scheme_auto_switch_touch_sets_active_scheme() {
    let mut res = scheme_resource();
    let events = vec![make_event(
        "TouchScreen/Finger0/Phase",
        InputValue::Axis(1.0),
    )];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.primary().active_scheme.as_deref(), Some("Touch"));
}

#[test]
fn scheme_auto_switch_touch_with_keyboard_prefers_keyboard_mouse() {
    let mut res = scheme_resource();
    let events = vec![
        make_event("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)),
        make_event("Keyboard/Space", InputValue::Button(true)),
    ];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(
        res.primary().active_scheme.as_deref(),
        Some("KeyboardMouse")
    );
}

// -- ActionEvent tests -------------------------------------------------

fn setup_action_event_resource() -> InputState {
    let toml_str = r#"
[input]
log_capacity = 64

[input.schemes]
KeyboardMouse = { requires = ["Keyboard", "Mouse"], default = true }
"#;
    let config = crate::config::InputConfig::from_toml(toml_str).unwrap();
    let mut res = InputState::with_config(&config).unwrap();
    assert!(res.action_maps.maps.is_empty());
    let asset = crate::config::InputConfig::from_asset_toml(
        r#"
[maps.Gameplay.actions.Jump]
type = "Button"

[[maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#,
    )
    .unwrap();
    let prepared = res.prepare_asset_maps("fixture", &asset).unwrap();
    res.apply_prepared_asset_maps(prepared);

    res.set_scheme(res.primary_user(), "KeyboardMouse").unwrap();
    res.primary_mut()
        .context_stack
        .push(crate::context::InputContextDescriptor {
            name: "Gameplay".to_string(),
            priority: 0,
            map: "Gameplay".to_string(),
            blocking: crate::InputBlocking::None,
        })
        .expect("input context should fit");
    res
}

fn tick_resource(res: &mut InputState, events: Vec<QueuedInputEvent>) {
    let mut provider = MockProvider::with_keyboard_and_mouse();
    for event in events {
        provider.enqueue(event);
    }
    res.set_provider(Box::new(provider));
    res.poll_tick(1.0 / 60.0).unwrap();
}

#[test]
fn resolve_current_raw_state_reuses_active_map_scratch() {
    let mut res = setup_action_event_resource();
    res.primary_mut().scratch.active_maps_owned.reserve(4);
    let active_maps_capacity = res.primary().scratch.active_maps_owned.capacity();

    res.resolve_current_raw_state(1.0 / 60.0);
    assert_eq!(
        res.primary().scratch.active_maps_owned.capacity(),
        active_maps_capacity
    );
    let active_action_capacity = res.primary().scratch.active_action_ids.capacity();

    res.resolve_current_raw_state(1.0 / 60.0);
    assert_eq!(
        res.primary().scratch.active_maps_owned.capacity(),
        active_maps_capacity
    );
    assert_eq!(
        res.primary().scratch.active_action_ids.capacity(),
        active_action_capacity
    );
}
