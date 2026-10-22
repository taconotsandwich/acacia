fn scheme_resource() -> InputResource {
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
    let mut resource = InputResource::with_config(&config).unwrap();
    let mut devices = crate::provider::MockProvider::with_keyboard_and_mouse()
        .devices()
        .to_vec();
    for (index, layout) in [(11, "Gamepad"), (12, "TouchScreen"), (13, "VRController")] {
        devices.push(crate::provider::DeviceInfo {
            id: DeviceId(index),
            device_type: layout,
            name: layout.into(),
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
    let events = vec![make_event("Keyboard/Space", ActionValue::Bool(true))];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("KeyboardMouse"));
    assert_eq!(res.pending_scheme_changes.len(), 1);
    assert_eq!(res.pending_scheme_changes[0].new_scheme, "KeyboardMouse");
    assert!(res.pending_scheme_changes[0].old_scheme.is_none());
}

#[test]
fn scheme_auto_switch_gamepad_sets_active_scheme() {
    let mut res = scheme_resource();
    let events = vec![make_event("Gamepad/South", ActionValue::Bool(true))];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("Gamepad"));
}

#[test]
fn scheme_auto_switch_uses_configured_provider_scheme() {
    let mut res = scheme_resource();
    res.set_scheme("KeyboardMouse").unwrap();
    res.action_maps.schemes.push(crate::mapping::ControlScheme {
        name: "VR".to_string(),
        requires: vec!["VRController".to_string()],
        default: false,
    });

    let events = vec![make_event(
        "VRController/Left/Trigger",
        ActionValue::Axis(1.0),
    )];
    detect_and_update_scheme(&events, &mut res);

    assert_eq!(res.active_scheme.as_deref(), Some("VR"));
    assert_eq!(res.action_maps.active_scheme.as_deref(), Some("VR"));
}

#[test]
fn scheme_auto_switch_no_change_emits_no_event() {
    let mut res = scheme_resource();
    res.active_scheme = Some("KeyboardMouse".to_string());
    res.action_maps.active_scheme = res.active_scheme.clone();
    let events = vec![make_event("Keyboard/A", ActionValue::Bool(true))];
    detect_and_update_scheme(&events, &mut res);
    assert!(res.pending_scheme_changes.is_empty());
}

#[test]
fn scheme_auto_switch_keyboard_overrides_gamepad_same_frame() {
    let mut res = scheme_resource();
    let events = vec![
        make_event("Gamepad/South", ActionValue::Bool(true)),
        make_event("Keyboard/Space", ActionValue::Bool(true)),
    ];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("KeyboardMouse"));
}

#[test]
fn process_raw_event_routes_touch_position() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event(
            "TouchScreen/Finger0/Position",
            ActionValue::Vector2([100.0, 200.0]),
        ),
        &mut raw,
        &mut interner,
    );
    assert_eq!(raw.touch.fingers[0].position, [100.0, 200.0]);
}

#[test]
fn process_raw_event_routes_touch_delta() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event(
            "TouchScreen/Finger0/Delta",
            ActionValue::Vector2([5.0, -3.0]),
        ),
        &mut raw,
        &mut interner,
    );
    assert_eq!(raw.touch.fingers[0].delta, [5.0, -3.0]);
}

#[test]
fn process_raw_event_routes_touch_pressure() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event("TouchScreen/Finger0/Pressure", ActionValue::Axis(0.8)),
        &mut raw,
        &mut interner,
    );
    assert!((raw.touch.fingers[0].pressure - 0.8).abs() < 1e-6);
}

#[test]
fn process_raw_event_routes_touch_phase_began() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event("TouchScreen/Finger0/Phase", ActionValue::Axis(1.0)),
        &mut raw,
        &mut interner,
    );
    assert_eq!(
        raw.touch.fingers[0].phase,
        crate::raw::touch::TouchPhase::Began
    );
    assert_eq!(raw.touch.touch_count, 1);
}

#[test]
fn process_raw_event_routes_touch_phase_ended_decrements_count() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event("TouchScreen/Finger0/Phase", ActionValue::Axis(1.0)),
        &mut raw,
        &mut interner,
    );
    assert_eq!(raw.touch.touch_count, 1);
    process_raw_event(
        &make_event("TouchScreen/Finger0/Phase", ActionValue::Axis(4.0)),
        &mut raw,
        &mut interner,
    );
    assert_eq!(
        raw.touch.fingers[0].phase,
        crate::raw::touch::TouchPhase::Ended
    );
    assert_eq!(raw.touch.touch_count, 0);
}

#[test]
fn process_raw_event_routes_touch_second_finger() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event(
            "TouchScreen/Finger1/Position",
            ActionValue::Vector2([300.0, 400.0]),
        ),
        &mut raw,
        &mut interner,
    );
    assert_eq!(raw.touch.fingers[1].position, [300.0, 400.0]);
}

#[test]
fn process_raw_event_ignores_out_of_range_finger() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    process_raw_event(
        &make_event(
            "TouchScreen/Finger99/Position",
            ActionValue::Vector2([1.0, 2.0]),
        ),
        &mut raw,
        &mut interner,
    );
    assert_eq!(raw.touch.touch_count, 0);
}

#[test]
fn scheme_auto_switch_touch_sets_active_scheme() {
    let mut res = scheme_resource();
    let events = vec![make_event(
        "TouchScreen/Finger0/Phase",
        ActionValue::Axis(1.0),
    )];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("Touch"));
}

#[test]
fn scheme_auto_switch_touch_with_keyboard_prefers_keyboard_mouse() {
    let mut res = scheme_resource();
    let events = vec![
        make_event("TouchScreen/Finger0/Phase", ActionValue::Axis(1.0)),
        make_event("Keyboard/Space", ActionValue::Bool(true)),
    ];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("KeyboardMouse"));
}

// -- ActionEvent tests -------------------------------------------------

fn setup_action_event_resource() -> InputResource {
    let toml_str = r#"
[input]
log_capacity = 64

[input.schemes]
KeyboardMouse = { requires = ["Keyboard", "Mouse"], default = true }
"#;
    let config = crate::config::InputConfig::from_toml(toml_str).unwrap();
    let mut res = InputResource::with_config(&config).unwrap();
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

    res.set_scheme("KeyboardMouse").unwrap();
    res.context_stack
        .push(crate::context::InputContextDescriptor {
            name: "Gameplay".to_string(),
            priority: 0,
            map: "Gameplay".to_string(),
            blocking: crate::InputBlocking::None,
        })
        .expect("input context should fit");
    res
}

fn tick_resource(res: &mut InputResource, events: Vec<RawInputEvent>) {
    res.frame += 1;
    res.time += 1.0 / 60.0;
    res.pending_action_events.clear();
    res.raw_state.begin_frame();

    for event in &events {
        process_raw_event(event, &mut res.raw_state, &mut res.interner);
    }

    let active_maps_owned: Vec<String> = res
        .context_stack
        .active_maps()
        .iter()
        .map(|s| s.to_string())
        .collect();
    let active_map_refs: Vec<&str> = active_maps_owned.iter().map(|s| s.as_str()).collect();

    crate::mapping::resolve_bindings(
        &res.action_maps,
        &active_map_refs,
        &res.raw_state,
        &res.interner,
        &mut res.intent_log,
        &mut res.accessibility,
        res.time,
        res.frame,
        &mut res.prev_values,
        &mut res.pending_action_events,
        &mut res.interaction_states,
        1.0 / 60.0,
    );
}

#[test]
fn resolve_current_raw_state_reuses_active_map_scratch() {
    let mut res = setup_action_event_resource();
    res.scratch.active_maps_owned.reserve(4);
    let active_maps_capacity = res.scratch.active_maps_owned.capacity();

    res.resolve_current_raw_state(1.0 / 60.0);
    assert_eq!(
        res.scratch.active_maps_owned.capacity(),
        active_maps_capacity
    );
    let active_action_capacity = res.scratch.active_action_ids.capacity();

    res.resolve_current_raw_state(1.0 / 60.0);
    assert_eq!(
        res.scratch.active_maps_owned.capacity(),
        active_maps_capacity
    );
    assert_eq!(
        res.scratch.active_action_ids.capacity(),
        active_action_capacity
    );
}
