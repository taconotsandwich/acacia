
use super::*;
use crate::control_path::DeviceId;
use crate::provider::MockProvider;

fn make_event(path: &str, value: ActionValue) -> RawInputEvent {
    RawInputEvent {
        device_id: DeviceId(0),
        control_path: path.to_string(),
        value,
    }
}

#[test]
fn drive_keyboard_held_tracks_press_hold_release_edges() {
    let mut input = InputResource::new();
    let id = |input: &mut InputResource, key: &str| {
        ControlId(input.interner.intern(&format!("Keyboard/{key}")))
    };

    // Frame 1: Right newly held -> press edge + held.
    input.drive_keyboard_held(&["ArrowRight"]);
    let right = id(&mut input, "ArrowRight");
    assert!(
        input.raw_state.keyboard.is_down(right),
        "newly held -> down"
    );
    assert!(
        input.raw_state.keyboard.is_held(right),
        "newly held -> held"
    );

    // Frame 2: still holding Right + newly press Space.
    input.drive_keyboard_held(&["ArrowRight", "Space"]);
    let space = id(&mut input, "Space");
    assert!(
        !input.raw_state.keyboard.is_down(right),
        "still-held key has no repeat down edge"
    );
    assert!(input.raw_state.keyboard.is_held(right), "still held");
    assert!(input.raw_state.keyboard.is_down(space), "space pressed");
    assert!(input.raw_state.keyboard.is_held(space), "space held");

    // Frame 3: release Space (drop it from the held set), keep Right.
    input.drive_keyboard_held(&["ArrowRight"]);
    assert!(
        input.raw_state.keyboard.is_up(space),
        "space released -> up"
    );
    assert!(
        !input.raw_state.keyboard.is_held(space),
        "space no longer held"
    );
    assert!(input.raw_state.keyboard.is_held(right), "right still held");

    // Frame 4: release everything.
    input.drive_keyboard_held::<&str>(&[]);
    assert!(
        input.raw_state.keyboard.is_up(right),
        "right released -> up"
    );
    assert!(!input.raw_state.keyboard.is_held(right), "nothing held");
}

#[test]
fn drive_pointer_sets_position_and_button_edges() {
    let mut input = InputResource::new();
    let button = |input: &mut InputResource, name: &str| {
        ControlId(input.interner.intern(&format!("Mouse/{name}")))
    };

    // Move to a position with the left button newly held.
    input.drive_pointer([10.0, 20.0], &["LeftButton"]);
    let left = button(&mut input, "LeftButton");
    assert_eq!(input.raw_state.mouse.position, [10.0, 20.0]);
    assert!(
        input.raw_state.mouse.is_down(left),
        "newly held -> down edge"
    );
    assert!(input.raw_state.mouse.is_held(left), "newly held -> held");

    // Move again while still holding: position + delta update, no repeat down.
    input.drive_pointer([13.0, 25.0], &["LeftButton"]);
    assert_eq!(input.raw_state.mouse.position, [13.0, 25.0]);
    assert_eq!(input.raw_state.mouse.delta, [3.0, 5.0]);
    assert!(
        !input.raw_state.mouse.is_down(left),
        "still held -> no down edge"
    );
    assert!(input.raw_state.mouse.is_held(left), "still held");

    // Release everything.
    input.drive_pointer::<&str>([13.0, 25.0], &[]);
    assert!(input.raw_state.mouse.is_up(left), "released -> up edge");
    assert!(!input.raw_state.mouse.is_held(left), "nothing held");
}

#[test]
fn drive_raw_helpers_reuse_control_id_scratch_capacity() {
    let mut input = InputResource::new();
    input.scratch.drive_desired_control_ids.reserve(8);
    input.scratch.drive_release_control_ids.reserve(8);
    let desired_capacity = input.scratch.drive_desired_control_ids.capacity();
    let release_capacity = input.scratch.drive_release_control_ids.capacity();

    input.drive_keyboard_held(&["ArrowLeft", "Space"]);
    input.drive_keyboard_held::<&str>(&[]);
    input.drive_pointer([1.0, 2.0], &["LeftButton", "RightButton"]);
    input.drive_pointer::<&str>([1.0, 2.0], &[]);

    assert!(input.scratch.drive_desired_control_ids.is_empty());
    assert!(input.scratch.drive_release_control_ids.is_empty());
    assert!(input.scratch.drive_desired_control_ids.capacity() >= desired_capacity);
    assert!(input.scratch.drive_release_control_ids.capacity() >= release_capacity);
}

fn register_four_byte_schema(input: &mut InputResource, name: &str) {
    let type_id = crate::types::custom_value_type_id(name);
    input.action_maps.value_schemas.insert(
        type_id,
        crate::types::CustomValueSchema {
            name: name.to_string(),
            type_id,
            schema_hash: crate::types::custom_value_schema_hash(
                name,
                [
                    ("B0", "bool"),
                    ("B1", "bool"),
                    ("B2", "bool"),
                    ("B3", "bool"),
                ],
            ),
            payload_size: 4,
            actuation: crate::types::CustomValueActuation::PayloadNonEmpty,
            fields: vec![
                crate::types::CustomValueFieldSchema {
                    name: "B0".to_string(),
                    field_type: "bool".to_string(),
                    offset: 0,
                    size: 1,
                },
                crate::types::CustomValueFieldSchema {
                    name: "B1".to_string(),
                    field_type: "bool".to_string(),
                    offset: 1,
                    size: 1,
                },
                crate::types::CustomValueFieldSchema {
                    name: "B2".to_string(),
                    field_type: "bool".to_string(),
                    offset: 2,
                    size: 1,
                },
                crate::types::CustomValueFieldSchema {
                    name: "B3".to_string(),
                    field_type: "bool".to_string(),
                    offset: 3,
                    size: 1,
                },
            ],
        },
    );
}

#[test]
fn input_resource_new_creates_valid_state() {
    let res = InputResource::new();
    assert_eq!(res.frame, 0);
    assert_eq!(res.time, 0.0);
    assert!(res.prev_values.is_empty());
    assert!(res.injected_frame.is_none());
    assert!(res.last_snapshot().is_none());
    assert!(!res.rebind.is_active());
    assert_eq!(res.context_stack.len(), 0);
}

#[test]
fn input_resource_default_equals_new() {
    let a = InputResource::new();
    let b = InputResource::default();
    assert_eq!(a.frame, b.frame);
    assert_eq!(a.time, b.time);
}

#[test]
fn input_resource_with_config_loads_from_toml() {
    let toml_str = r#"
[input]
log_capacity = 64
default_scheme = "KeyboardMouse"

[input.schemes]
KeyboardMouse = { devices = ["Keyboard", "Mouse"] }

[input.maps.Gameplay.actions.Jump]
type = "Button"

[[input.maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#;
    let config = crate::config::InputConfig::from_toml(toml_str).unwrap();
    let res = InputResource::with_config(&config).unwrap();
    assert_eq!(res.frame, 0);
    let jump_id = res.interner.lookup("Gameplay/Jump");
    assert!(
        jump_id.is_some(),
        "Gameplay/Jump should be interned by config"
    );
}

#[test]
fn process_raw_event_routes_keyboard_press() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Keyboard/Space", ActionValue::Bool(true)),
        &mut raw,
        &mut interner,
    );

    let id = interner.lookup("Keyboard/Space").unwrap();
    assert!(raw.keyboard.is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_keyboard_release() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Keyboard/Space", ActionValue::Bool(true)),
        &mut raw,
        &mut interner,
    );
    process_raw_event(
        &make_event("Keyboard/Space", ActionValue::Bool(false)),
        &mut raw,
        &mut interner,
    );

    let id = interner.lookup("Keyboard/Space").unwrap();
    assert!(!raw.keyboard.is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_mouse_button() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Mouse/LeftButton", ActionValue::Bool(true)),
        &mut raw,
        &mut interner,
    );

    let id = interner.lookup("Mouse/LeftButton").unwrap();
    assert!(raw.mouse.is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_mouse_delta() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Mouse/Delta", ActionValue::Vector2([3.0, -1.5])),
        &mut raw,
        &mut interner,
    );

    assert_eq!(raw.mouse.delta, [3.0, -1.5]);
}

#[test]
fn process_raw_event_routes_mouse_scroll() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Mouse/ScrollDelta", ActionValue::Vector2([0.0, 1.0])),
        &mut raw,
        &mut interner,
    );

    assert_eq!(raw.mouse.scroll_delta, [0.0, 1.0]);
}

#[test]
fn process_raw_event_routes_gamepad_button() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Gamepad/South", ActionValue::Bool(true)),
        &mut raw,
        &mut interner,
    );

    assert_eq!(raw.gamepads.len(), 1);
    let id = interner.lookup("Gamepad/South").unwrap();
    assert!(raw.gamepads[0].is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_gamepad_axis() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Gamepad/LeftStickX", ActionValue::Axis(0.75)),
        &mut raw,
        &mut interner,
    );

    assert_eq!(raw.gamepads.len(), 1);
    let id = interner.lookup("Gamepad/LeftStickX").unwrap();
    let axis_val = raw.gamepads[0]
        .axes
        .get(&crate::control_path::ControlId(id))
        .copied()
        .unwrap_or(0.0);
    assert!((axis_val - 0.75).abs() < 1e-6);
}

#[test]
fn process_raw_event_stores_custom_provider_value() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("VR/TriggerLeft", ActionValue::Axis(0.5)),
        &mut raw,
        &mut interner,
    );

    assert!(raw.gamepads.is_empty());
    let id = interner.lookup("VR/TriggerLeft").unwrap();
    assert_eq!(
        raw.generic(crate::control_path::ControlId(id)),
        Some(ActionValue::Axis(0.5))
    );
}

#[test]
fn poll_tick_rejects_unregistered_custom_provider_payload() {
    let mut res = InputResource::new();
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let schema_hash = crate::types::custom_value_schema_hash(
        "HandJoint",
        [
            ("B0", "bool"),
            ("B1", "bool"),
            ("B2", "bool"),
            ("B3", "bool"),
        ],
    );
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".to_string(),
        value: ActionValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick();

    assert!(res.interner.lookup("XRController/Left/Joint").is_none());
}

#[test]
fn poll_tick_accepts_registered_custom_provider_payload() {
    let mut res = InputResource::new();
    register_four_byte_schema(&mut res, "HandJoint");
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".to_string(),
        value: ActionValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick();

    let id = res.interner.lookup("XRController/Left/Joint").unwrap();
    assert_eq!(
        res.raw_state.generic(crate::control_path::ControlId(id)),
        Some(ActionValue::custom(type_id, schema_hash, [1, 2, 3, 4]))
    );
}

#[test]
fn poll_tick_uses_presence_actuation_for_zero_byte_custom_payload() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input]

[valueTypes.Marker]
actuation = "presence"

[input.maps.XR.actions.Marker]
type = "PassThrough"
value = "Marker"

[[input.maps.XR.actions.Marker.bindings]]
path = "XRController/Left/Marker"
"#,
    )
    .unwrap();
    let mut res = InputResource::with_config(&config).unwrap();
    res.context_stack
        .push(crate::context::InputContextDescriptor {
            name: "XR".to_string(),
            priority: 0,
            maps: vec!["XR".to_string()],
            consume_all: false,
            modal: false,
        });
    let action_id = ActionId(res.interner.lookup("XR/Marker").unwrap());
    let type_id = crate::types::custom_value_type_id("Marker");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Marker".to_string(),
        value: ActionValue::custom(type_id, schema_hash, []),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick();

    let evt = res
        .pending_action_events
        .iter()
        .find(|event| event.action_id == action_id)
        .expect("presence marker should emit a pass-through event");
    assert_eq!(evt.phase, ActionPhase::Performed);
    assert!(evt.value.as_bool());
}

#[test]
fn consume_all_reuses_action_id_scratch() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input]
log_capacity = 64

[input.maps.Gameplay.actions.Jump]
type = "Button"

[[input.maps.Gameplay.actions.Jump.bindings]]
path = "Keyboard/Space"

[input.maps.Gameplay.actions.Fire]
type = "Button"

[[input.maps.Gameplay.actions.Fire.bindings]]
path = "Mouse/LeftButton"
"#,
    )
    .unwrap();
    let mut res = InputResource::with_config(&config).unwrap();
    res.context_stack
        .push(crate::context::InputContextDescriptor {
            name: "Gameplay".to_string(),
            priority: 0,
            maps: vec!["Gameplay".to_string()],
            consume_all: true,
            modal: false,
        });
    let jump_id = ActionId(res.interner.lookup("Gameplay/Jump").unwrap());
    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/Space".to_string(),
        value: ActionValue::Bool(true),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick();
    let capacity = res.scratch.consume_all_action_ids.capacity();
    assert!(capacity >= 2);
    assert!(res.scratch.consume_all_action_ids.is_empty());
    assert!(
        !res.intent_log.was_pressed_this_frame(
            jump_id,
            res.frame,
            Some(crate::intent_log::CONSUME_ALL_BIT)
        ),
        "consume_all context should mark this frame's intent with the reserved bit"
    );

    let mut provider = MockProvider::with_keyboard_and_mouse();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(0),
        control_path: "Keyboard/Space".to_string(),
        value: ActionValue::Bool(false),
    });
    res.set_provider(Box::new(provider));
    res.poll_tick();
    assert_eq!(res.scratch.consume_all_action_ids.capacity(), capacity);
    assert!(res.scratch.consume_all_action_ids.is_empty());
}

#[test]
fn poll_tick_rejects_wrong_schema_hash_custom_provider_payload() {
    let mut res = InputResource::new();
    register_four_byte_schema(&mut res, "HandJoint");
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".to_string(),
        value: ActionValue::custom(type_id, 12345, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    res.poll_tick();

    assert!(res.interner.lookup("XRController/Left/Joint").is_none());
}

#[test]
fn poll_tick_rejects_wrong_sized_injected_custom_action() {
    let config = crate::config::InputConfig::from_toml(
        r#"
[input]

[valueTypes.HandJoint]
fields = [
  { name = "B0", type = "Button" },
  { name = "B1", type = "Button" },
  { name = "B2", type = "Button" },
  { name = "B3", type = "Button" },
]

[input.maps.Test.actions.Hand]
type = "PassThrough"
value = "HandJoint"
"#,
    )
    .unwrap();
    let mut res = InputResource::with_config(&config).unwrap();
    let action_id = ActionId(res.interner.lookup("Test/Hand").unwrap());
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    res.inject_frame_input(FrameInput {
        frame: 1,
        timestamp: 0.1,
        actions: vec![crate::snapshot::FrameActionState {
            action_id,
            phase: ActionPhase::Performed,
            value: ActionValue::custom(type_id, schema_hash, [1, 2, 3]),
        }],
    });

    res.poll_tick();

    assert_eq!(
        res.intent_log.current_value(action_id, None),
        ActionValue::None
    );
}

#[test]
fn inject_frame_input_sets_injected_field() {
    let mut res = InputResource::new();
    let fi = crate::snapshot::FrameInput {
        frame: 5,
        timestamp: 1.0,
        actions: vec![],
    };
    res.inject_frame_input(fi.clone());
    assert!(res.injected_frame.is_some());
    let stored = res.injected_frame.as_ref().unwrap();
    assert_eq!(stored.frame, fi.frame);
}

#[test]
fn snapshot_history_starts_empty() {
    let res = InputResource::new();
    assert!(res.snapshot_history.is_empty());
    assert!(res.last_snapshot().is_none());
}

#[test]
fn snapshot_history_caps_at_capacity() {
    let mut res = InputResource::new();
    for i in 0..70u64 {
        res.push_snapshot(FrameInput {
            frame: i,
            timestamp: i as f64,
            actions: vec![],
        });
    }
    assert_eq!(res.snapshot_history.len(), SNAPSHOT_HISTORY_CAPACITY);
    assert_eq!(res.last_snapshot().unwrap().frame, 69);
}

#[test]
fn scheme_auto_switch_keyboard_sets_active_scheme() {
    let mut res = InputResource::new();
    let events = vec![make_event("Keyboard/Space", ActionValue::Bool(true))];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("keyboard_mouse"));
    assert_eq!(res.pending_scheme_changes.len(), 1);
    assert_eq!(res.pending_scheme_changes[0].new_scheme, "keyboard_mouse");
    assert!(res.pending_scheme_changes[0].old_scheme.is_none());
}

#[test]
fn scheme_auto_switch_gamepad_sets_active_scheme() {
    let mut res = InputResource::new();
    let events = vec![make_event("Gamepad/South", ActionValue::Bool(true))];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("gamepad"));
}

#[test]
fn scheme_auto_switch_uses_configured_provider_scheme() {
    let mut res = InputResource::new();
    res.action_maps.schemes.push(crate::mapping::ControlScheme {
        name: "VR".to_string(),
        devices: vec!["VRController".to_string()],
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
    let mut res = InputResource::new();
    res.active_scheme = Some("keyboard_mouse".to_string());
    let events = vec![make_event("Keyboard/A", ActionValue::Bool(true))];
    detect_and_update_scheme(&events, &mut res);
    assert!(res.pending_scheme_changes.is_empty());
}

#[test]
fn scheme_auto_switch_keyboard_overrides_gamepad_same_frame() {
    let mut res = InputResource::new();
    let events = vec![
        make_event("Gamepad/South", ActionValue::Bool(true)),
        make_event("Keyboard/Space", ActionValue::Bool(true)),
    ];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("keyboard_mouse"));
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
    let mut res = InputResource::new();
    let events = vec![make_event(
        "TouchScreen/Finger0/Phase",
        ActionValue::Axis(1.0),
    )];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("touch"));
}

#[test]
fn scheme_auto_switch_touch_with_keyboard_prefers_keyboard_mouse() {
    let mut res = InputResource::new();
    let events = vec![
        make_event("TouchScreen/Finger0/Phase", ActionValue::Axis(1.0)),
        make_event("Keyboard/Space", ActionValue::Bool(true)),
    ];
    detect_and_update_scheme(&events, &mut res);
    assert_eq!(res.active_scheme.as_deref(), Some("keyboard_mouse"));
}

// -- ActionEvent tests -------------------------------------------------

fn setup_action_event_resource() -> InputResource {
    let toml_str = r#"
[input]
log_capacity = 64
default_scheme = "KeyboardMouse"

[input.schemes]
KeyboardMouse = { devices = ["Keyboard", "Mouse"] }

[input.maps.Gameplay.actions.Jump]
type = "Button"

[[input.maps.Gameplay.actions.Jump.bindings]]
scheme = "KeyboardMouse"
path = "Keyboard/Space"
"#;
    let config = crate::config::InputConfig::from_toml(toml_str).unwrap();
    let mut res = InputResource::with_config(&config).unwrap();
    res.context_stack
        .push(crate::context::InputContextDescriptor {
            name: "Gameplay".to_string(),
            priority: 0,
            maps: vec!["Gameplay".to_string()],
            consume_all: false,
            modal: false,
        });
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
        res.tick_rate,
    );
}

#[test]
fn resolve_current_raw_state_reuses_active_map_scratch() {
    let mut res = setup_action_event_resource();
    res.scratch.active_maps_owned.reserve(4);
    let active_maps_capacity = res.scratch.active_maps_owned.capacity();

    res.resolve_current_raw_state();
    assert_eq!(
        res.scratch.active_maps_owned.capacity(),
        active_maps_capacity
    );
    let active_action_capacity = res.scratch.active_action_ids.capacity();

    res.resolve_current_raw_state();
    assert_eq!(
        res.scratch.active_maps_owned.capacity(),
        active_maps_capacity
    );
    assert_eq!(
        res.scratch.active_action_ids.capacity(),
        active_action_capacity
    );
}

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
    res.resolve_current_raw_state();

    assert!(res.intent_log.is_pressed(jump_id, None));
    assert!(res
        .intent_log
        .was_pressed_this_frame(jump_id, res.frame, None));
    assert!(res.pending_action_events.iter().any(
        |event| event.action_id == jump_id && event.phase == crate::types::ActionPhase::Started
    ));

    res.raw_state.begin_frame();
    res.resolve_current_raw_state();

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
    res.poll_tick();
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
    res.poll_tick();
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
    res.poll_tick();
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
    res.poll_tick();
    assert_eq!(res.pending_device_connected.len(), 2);
    // Second tick: no new devices
    let mock2 = crate::provider::MockProvider::with_keyboard_and_mouse();
    res.set_provider(Box::new(mock2));
    res.poll_tick();
    assert_eq!(res.pending_device_connected.len(), 0);
}
