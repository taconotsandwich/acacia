use acacia_core::Vector2;
use super::*;
use crate::control_path::InputDeviceId;
use crate::provider::MockProvider;

#[test]
fn drive_keyboard_held_tracks_press_hold_release_edges() {
    let mut input = InputState::new();
    let id = |input: &mut InputState, key: &str| {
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
    let mut input = InputState::new();
    let button = |input: &mut InputState, name: &str| {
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
    let mut input = InputState::new();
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

fn register_four_byte_schema(input: &mut InputState, name: &str) {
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
    let res = InputState::new();
    assert_eq!(res.frame, 0);
    assert_eq!(res.time, 0.0);
    assert!(res.primary().prev_values.is_empty());
    assert!(res.primary().injected_frame.is_none());
    assert!(res.primary().last_snapshot().is_none());
    assert!(!res.primary().rebind.is_active());
    assert_eq!(res.primary().context_stack.len(), 0);
}

#[test]
fn input_resource_default_equals_new() {
    let a = InputState::new();
    let b = InputState::default();
    assert_eq!(a.frame, b.frame);
    assert_eq!(a.time, b.time);
}

#[test]
fn input_resource_loads_maps_from_an_owned_asset() {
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

    assert_eq!(res.frame, 0);
    let jump_id = res.action_maps.action_id("Gameplay/Jump");
    assert!(
        jump_id.is_some(),
        "Gameplay/Jump should be installed by its asset"
    );
}

#[test]
fn process_raw_event_routes_keyboard_press() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Keyboard/Space", InputValue::Button(true)).intern(&mut interner),
        &mut raw,
        &interner,
    );

    let id = interner.lookup("Keyboard/Space").unwrap();
    assert!(raw.keyboard.is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_keyboard_release() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Keyboard/Space", InputValue::Button(true)).intern(&mut interner),
        &mut raw,
        &interner,
    );
    process_raw_event(
        &make_event("Keyboard/Space", InputValue::Button(false)).intern(&mut interner),
        &mut raw,
        &interner,
    );

    let id = interner.lookup("Keyboard/Space").unwrap();
    assert!(!raw.keyboard.is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_mouse_button() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Mouse/LeftButton", InputValue::Button(true)).intern(&mut interner),
        &mut raw,
        &interner,
    );

    let id = interner.lookup("Mouse/LeftButton").unwrap();
    assert!(raw.mouse.is_held(crate::control_path::ControlId(id)));
}

#[test]
fn process_raw_event_routes_mouse_delta() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Mouse/Delta", InputValue::Vector2(Vector2::new(3.0, -1.5))).intern(&mut interner),
        &mut raw,
        &interner,
    );

    assert_eq!(raw.mouse.delta, [3.0, -1.5]);
}

#[test]
fn process_raw_event_routes_mouse_scroll() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();

    process_raw_event(
        &make_event("Mouse/ScrollDelta", InputValue::Vector2(Vector2::new(0.0, 1.0))).intern(&mut interner),
        &mut raw,
        &interner,
    );

    assert_eq!(raw.mouse.scroll_delta, [0.0, 1.0]);
}

#[test]
fn primary_touch_keeps_contact_order_and_slot_identity() {
    let mut raw = RawDeviceState::new();
    let mut interner = ControlPathInterner::new();
    for (path, value) in [
        ("TouchScreen/Finger3/Position", InputValue::Vector2(Vector2::new(10.0, 20.0))),
        ("TouchScreen/Finger3/Phase", InputValue::Axis(1.0)),
        ("TouchScreen/Finger0/Position", InputValue::Vector2(Vector2::new(90.0, 80.0))),
        ("TouchScreen/Finger0/Phase", InputValue::Axis(1.0)),
    ] {
        let event = make_event(path, value).intern(&mut interner);
        process_raw_event(&event, &mut raw, &interner);
    }
    assert_eq!(raw.touch.primary_position(), [10.0, 20.0]);
    assert_eq!(raw.touch.fingers[3].id, 3);
}
