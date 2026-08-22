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

    let error = res
        .poll_tick()
        .expect_err("unregistered custom input must be rejected");
    assert_eq!(
        error,
        InputPollError::UnregisteredCustomValue {
            location: InputValueLocation::RawEvent {
                control_path: "XRController/Left/Joint".to_string(),
            },
            type_id,
        }
    );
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

    res.poll_tick()
        .expect("registered custom input should poll");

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

    res.poll_tick()
        .expect("valid presence custom input should poll");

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

    res.poll_tick().expect("valid input should poll");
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
    res.poll_tick().expect("valid input should poll");
    assert_eq!(res.scratch.consume_all_action_ids.capacity(), capacity);
    assert!(res.scratch.consume_all_action_ids.is_empty());
}

#[test]
fn poll_tick_rejects_wrong_schema_hash_custom_provider_payload() {
    let mut res = InputResource::new();
    register_four_byte_schema(&mut res, "HandJoint");
    let type_id = crate::types::custom_value_type_id("HandJoint");
    let expected_schema_hash = res.action_maps.custom_value_schema_hash(type_id);
    let mut provider = MockProvider::new();
    provider.enqueue(RawInputEvent {
        device_id: DeviceId(7),
        control_path: "XRController/Left/Joint".to_string(),
        value: ActionValue::custom(type_id, 12345, [1, 2, 3, 4]),
    });
    res.set_provider(Box::new(provider));

    let error = res
        .poll_tick()
        .expect_err("wrong custom schema hash must be rejected");
    assert_eq!(
        error,
        InputPollError::CustomValueSchemaHashMismatch {
            location: InputValueLocation::RawEvent {
                control_path: "XRController/Left/Joint".to_string(),
            },
            value_type: "HandJoint".to_string(),
            type_id,
            expected: expected_schema_hash,
            actual: 12345,
        }
    );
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

    let error = res
        .poll_tick()
        .expect_err("wrong custom payload size must be rejected");
    assert_eq!(
        error,
        InputPollError::CustomValuePayloadSizeMismatch {
            location: InputValueLocation::InjectedAction { action_id },
            value_type: "HandJoint".to_string(),
            type_id,
            expected: 4,
            actual: 3,
        }
    );
    assert_eq!(
        res.intent_log.current_value(action_id, None),
        ActionValue::None
    );
    assert_eq!((res.frame, res.snapshot_history.len()), (0, 0));
    assert!(res.injected_frame.is_some());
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
