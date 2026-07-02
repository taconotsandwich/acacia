use acacia_ecs::world::World;
use acacia_input::{ActionId, ActionPhase, ActionValue, DeviceId, InputResource, RawInputEvent};

use acacia_scripting_core::ffi::world_ptr::{clear_world_ptr, set_world_ptr};
use acacia_scripting_core::{
    FfiActionEvent, FfiActionPhase, FfiBool, FfiControlValue, FfiGamepadModel, FfiIntentEntry,
    FfiVec2, StatusCode,
};

use super::common::ffi_control_value_none;
use super::*;

fn setup_world_with_input() -> World {
    let mut world = World::new();
    world.insert_resource(InputResource::new());
    world
}

fn setup_world_with_typed_action(action_name: &str, action_type: &str) -> (World, u32) {
    setup_world_with_typed_value_action(action_name, action_type, None)
}

fn setup_world_with_typed_value_action(
    action_name: &str,
    action_type: &str,
    value_type: Option<&str>,
) -> (World, u32) {
    let value_line = value_type
        .map(|value| format!("value = \"{value}\""))
        .unwrap_or_default();
    let schema_lines = value_type
        .and_then(
            |value| match acacia_input::ActionValueType::from_editor_name(value) {
                acacia_input::ActionValueType::Custom(_) => Some(format!(
                    r#"[valueTypes.{value}]
fields = [
  {{ name = "B0", type = "Button" }},
  {{ name = "B1", type = "Button" }},
  {{ name = "B2", type = "Button" }},
  {{ name = "B3", type = "Button" }},
]
"#
                )),
                _ => None,
            },
        )
        .unwrap_or_default();
    let toml_str = format!(
        r#"
[input]
{schema_lines}
[input.maps.Test.actions.{action_name}]
type = "{action_type}"
{value_line}
[[input.maps.Test.actions.{action_name}.bindings]]
path = "Keyboard/Space"
"#
    );
    let config = acacia_input::config::InputConfig::from_toml(&toml_str).unwrap();
    let res = InputResource::with_config(&config).unwrap();
    let action_path = format!("Test/{action_name}");
    let action_id = res.interner.lookup(&action_path).unwrap();
    let mut world = World::new();
    world.insert_resource(res);
    (world, action_id)
}

fn setup_world_with_zero_byte_custom_value_action(
    action_name: &str,
    value_name: &str,
) -> (World, u32) {
    let toml_str = format!(
        r#"
[input]
[valueTypes.{value_name}]
fields = []
[input.maps.Test.actions.{action_name}]
type = "PassThrough"
value = "{value_name}"
[[input.maps.Test.actions.{action_name}.bindings]]
path = "Keyboard/Space"
"#
    );
    let config = acacia_input::config::InputConfig::from_toml(&toml_str).unwrap();
    let res = InputResource::with_config(&config).unwrap();
    let action_path = format!("Test/{action_name}");
    let action_id = res.interner.lookup(&action_path).unwrap();
    let mut world = World::new();
    world.insert_resource(res);
    (world, action_id)
}

fn register_four_byte_custom_schema(input: &mut InputResource, name: &str) {
    let type_id = acacia_input::custom_value_type_id(name);
    input.action_maps.value_schemas.insert(
        type_id,
        acacia_input::CustomValueSchema {
            name: name.to_string(),
            type_id,
            schema_hash: acacia_input::custom_value_schema_hash(
                name,
                [
                    ("B0", "bool"),
                    ("B1", "bool"),
                    ("B2", "bool"),
                    ("B3", "bool"),
                ],
            ),
            payload_size: 4,
            actuation: acacia_input::CustomValueActuation::PayloadNonEmpty,
            fields: vec![
                acacia_input::CustomValueFieldSchema {
                    name: "B0".to_string(),
                    field_type: "bool".to_string(),
                    offset: 0,
                    size: 1,
                },
                acacia_input::CustomValueFieldSchema {
                    name: "B1".to_string(),
                    field_type: "bool".to_string(),
                    offset: 1,
                    size: 1,
                },
                acacia_input::CustomValueFieldSchema {
                    name: "B2".to_string(),
                    field_type: "bool".to_string(),
                    offset: 2,
                    size: 1,
                },
                acacia_input::CustomValueFieldSchema {
                    name: "B3".to_string(),
                    field_type: "bool".to_string(),
                    offset: 3,
                    size: 1,
                },
            ],
        },
    );
}

fn register_zero_byte_custom_schema(input: &mut InputResource, name: &str) {
    let type_id = acacia_input::custom_value_type_id(name);
    input.action_maps.value_schemas.insert(
        type_id,
        acacia_input::CustomValueSchema {
            name: name.to_string(),
            type_id,
            schema_hash: acacia_input::custom_value_schema_hash(
                name,
                std::iter::empty::<(&str, &str)>(),
            ),
            payload_size: 0,
            actuation: acacia_input::CustomValueActuation::PayloadNonEmpty,
            fields: Vec::new(),
        },
    );
}

fn setup_world_with_action(action_name: &str) -> (World, u32) {
    setup_world_with_typed_action(action_name, "Button")
}

struct StaticProvider {
    devices: Vec<acacia_input::provider::DeviceInfo>,
}

impl acacia_input::InputProvider for StaticProvider {
    fn poll(&mut self, _events: &mut Vec<RawInputEvent>) {}

    fn devices(&self) -> &[acacia_input::provider::DeviceInfo] {
        &self.devices
    }

    fn set_haptics(&mut self, _device_id: DeviceId, _low: f32, _high: f32, _duration_secs: f32) {}

    fn stop_haptics(&mut self, _device_id: DeviceId) {}
}

// --- find_action ---

#[test]
fn find_action_null_ptr_returns_zero() {
    let id = unsafe { acacia_input_find_action(std::ptr::null(), 5) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_negative_len_returns_zero() {
    let name = b"Jump";
    let id = unsafe { acacia_input_find_action(name.as_ptr(), -1) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_invalid_utf8_returns_zero() {
    let bad = [0xFF, 0xFE];
    let id = unsafe { acacia_input_find_action(bad.as_ptr(), bad.len() as i32) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_no_world_returns_zero() {
    clear_world_ptr();
    let name = b"Test/Jump";
    let id = unsafe { acacia_input_find_action(name.as_ptr(), name.len() as i32) };
    assert_eq!(id, 0);
}

#[test]
fn find_action_with_world_finds_interned_action() {
    let (mut world, expected_id) = setup_world_with_action("Jump");
    set_world_ptr(&mut world as *mut World);
    let name = b"Test/Jump";
    let id = unsafe { acacia_input_find_action(name.as_ptr(), name.len() as i32) };
    assert_eq!(id, expected_id as u64 + 1);
    clear_world_ptr();
}

#[test]
fn find_action_unknown_name_returns_zero() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let name = b"Unknown/Action";
    let id = unsafe { acacia_input_find_action(name.as_ptr(), name.len() as i32) };
    assert_eq!(id, 0);
    clear_world_ptr();
}

#[test]
fn action_value_kind_no_world_returns_none() {
    clear_world_ptr();
    assert_eq!(acacia_input_action_value_kind(1), 0);
}

#[test]
fn action_value_kind_reports_declared_type() {
    let (mut world, jump_id) = setup_world_with_typed_action("Jump", "Button");
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_action_value_kind(jump_id as u64 + 1), 1);
    clear_world_ptr();

    let (mut world, aim_id) = setup_world_with_typed_action("Aim", "Axis");
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_action_value_kind(aim_id as u64 + 1), 2);
    clear_world_ptr();

    let (mut world, move_id) = setup_world_with_typed_action("Move", "Vector2");
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_action_value_kind(move_id as u64 + 1), 3);
    clear_world_ptr();

    let (mut world, pose_id) =
        setup_world_with_typed_value_action("HandPose", "PassThrough", Some("Pose"));
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_action_value_kind(pose_id as u64 + 1), 6);
    clear_world_ptr();

    let (mut world, custom_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_action_value_kind(custom_id as u64 + 1), 255);
    clear_world_ptr();
}

#[test]
fn action_value_type_id_reports_custom_hash() {
    let (mut world, custom_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    set_world_ptr(&mut world as *mut World);

    assert_eq!(
        acacia_input_action_value_type_id(custom_id as u64 + 1),
        acacia_input::custom_value_type_id("HandJoint")
    );

    clear_world_ptr();
}

// --- is_pressed / was_pressed / was_released ---

#[test]
fn is_pressed_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_is_pressed(1), FfiBool::FALSE);
}

#[test]
fn is_pressed_with_world_no_intents_returns_false() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_is_pressed(1), FfiBool::FALSE);
    clear_world_ptr();
}

#[test]
fn is_pressed_with_intent() {
    let (mut world, action_id) = setup_world_with_action("Jump");
    {
        let input = world.resource_mut::<InputResource>();
        input.intent_log.push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Started,
            value: ActionValue::Bool(true),
            timestamp: 0.1,
            frame: 1,
            consumed: 0,
        });
    }
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_is_pressed(action_id as u64 + 1), FfiBool::TRUE);
    clear_world_ptr();
}

#[test]
fn was_pressed_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_was_pressed(1), FfiBool::FALSE);
}

#[test]
fn was_released_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_was_released(1), FfiBool::FALSE);
}

// --- get_value ---

#[test]
fn get_value_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_get_value(1, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_value_no_world_writes_zero() {
    clear_world_ptr();
    let mut value: f32 = 999.0;
    let status = unsafe { acacia_input_get_value(1, &mut value as *mut f32) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value, 0.0);
}

#[test]
fn get_value_with_axis_intent() {
    let (mut world, action_id) = setup_world_with_action("Aim");
    {
        let input = world.resource_mut::<InputResource>();
        input.intent_log.push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: ActionValue::Axis(0.75),
            timestamp: 0.1,
            frame: 1,
            consumed: 0,
        });
    }
    set_world_ptr(&mut world as *mut World);
    let mut value: f32 = 0.0;
    let status = unsafe { acacia_input_get_value(action_id as u64 + 1, &mut value as *mut f32) };
    assert_eq!(status, StatusCode::Ok);
    assert!((value - 0.75).abs() < 1e-6);
    clear_world_ptr();
}

// --- get_value_bool ---

#[test]
fn get_value_bool_no_world_returns_false() {
    clear_world_ptr();
    let result = unsafe { acacia_input_get_value_bool(1) };
    assert_eq!(result, FfiBool::FALSE);
}

// --- get_value_vec2 ---

#[test]
fn get_value_vec2_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_get_value_vec2(1, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_value_vec2_no_world_writes_zero() {
    clear_world_ptr();
    let mut v = FfiVec2 { x: 99.0, y: 99.0 };
    let status = unsafe { acacia_input_get_value_vec2(1, &mut v as *mut FfiVec2) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(v.x, 0.0);
    assert_eq!(v.y, 0.0);
}

#[test]
fn get_value_tagged_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_get_value_tagged(1, std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn get_value_tagged_no_world_writes_none() {
    clear_world_ptr();
    let mut value = FfiControlValue {
        value_type: 99,
        value_f0: 1.0,
        value_f1: 1.0,
        value_f2: 1.0,
        value_f3: 1.0,
        value_f4: 1.0,
        value_f5: 1.0,
        value_f6: 1.0,
        custom_type_id: 99,
        custom_schema_hash: 99,
        custom_actuated: 99,
        payload_len: 99,
    };
    let status = unsafe { acacia_input_get_value_tagged(1, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 0);
    assert_eq!(value.payload_len, 0);
}

#[test]
fn get_value_tagged_reads_pose_value() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandPose", "PassThrough", Some("Pose"));
    {
        let input = world.resource_mut::<InputResource>();
        input.intent_log.push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: ActionValue::Pose {
                position: [1.0, 2.0, 3.0],
                rotation: [0.0, 0.5, 0.0, 0.8660254],
            },
            timestamp: 0.1,
            frame: 1,
            consumed: 0,
        });
    }
    set_world_ptr(&mut world as *mut World);

    let mut value = ffi_control_value_none();
    let status = unsafe { acacia_input_get_value_tagged(action_id as u64 + 1, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 6);
    assert_eq!(value.value_f0, 1.0);
    assert_eq!(value.value_f1, 2.0);
    assert_eq!(value.value_f2, 3.0);
    assert_eq!(value.value_f3, 0.0);
    assert_eq!(value.value_f4, 0.5);
    assert_eq!(value.value_f5, 0.0);
    assert_eq!(value.value_f6, 0.8660254);

    clear_world_ptr();
}

#[test]
fn get_value_custom_reads_matching_payload() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    {
        let input = world.resource_mut::<InputResource>();
        let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        input.intent_log.push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: ActionValue::custom(type_id, schema_hash, [1, 2, 3, 4]),
            timestamp: 0.1,
            frame: 1,
            consumed: 0,
        });
    }
    set_world_ptr(&mut world as *mut World);

    let mut required = -1;
    let status = unsafe {
        acacia_input_get_value_custom(
            action_id as u64 + 1,
            type_id,
            acacia_input_action_value_schema_hash(action_id as u64 + 1),
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 4);

    let mut payload = [0u8; 4];
    let status = unsafe {
        acacia_input_get_value_custom(
            action_id as u64 + 1,
            type_id,
            acacia_input_action_value_schema_hash(action_id as u64 + 1),
            payload.as_mut_ptr(),
            payload.len() as i32,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 4);
    assert_eq!(payload, [1, 2, 3, 4]);

    clear_world_ptr();
}

#[test]
fn get_value_custom_distinguishes_empty_payload_from_missing_value() {
    let (mut world, action_id) = setup_world_with_zero_byte_custom_value_action("Marker", "Marker");
    let type_id = acacia_input::custom_value_type_id("Marker");
    let schema_hash = world
        .resource::<InputResource>()
        .action_maps
        .custom_value_schema_hash(type_id);
    set_world_ptr(&mut world as *mut World);

    let mut required = -1;
    let status = unsafe {
        acacia_input_get_value_custom(
            action_id as u64 + 1,
            type_id,
            schema_hash,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::ComponentNotFound);
    assert_eq!(required, 0);

    clear_world_ptr();
    {
        let input = world.resource_mut::<InputResource>();
        input.intent_log.push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: ActionValue::custom(type_id, schema_hash, []),
            timestamp: 0.1,
            frame: 1,
            consumed: 0,
        });
    }
    set_world_ptr(&mut world as *mut World);

    required = -1;
    let status = unsafe {
        acacia_input_get_value_custom(
            action_id as u64 + 1,
            type_id,
            schema_hash,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 0);

    clear_world_ptr();
}

// --- get_phase ---

#[test]
fn get_phase_no_world_returns_waiting() {
    clear_world_ptr();
    assert_eq!(acacia_input_get_phase(1), FfiActionPhase::WAITING);
}

// --- was_performed_within / was_released_within ---

#[test]
fn was_performed_within_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_was_performed_within(1, 1.0), FfiBool::FALSE);
}

#[test]
fn was_released_within_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_was_released_within(1, 1.0), FfiBool::FALSE);
}

// --- phase_duration ---

#[test]
fn phase_duration_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_phase_duration(1), 0.0);
}

// --- press_count ---

#[test]
fn press_count_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_press_count(1, 1.0), 0);
}

// --- read_history ---

#[test]
fn read_history_null_ptr_returns_count() {
    clear_world_ptr();
    let count = unsafe { acacia_input_read_history(1, 1.0, std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
}

#[test]
fn read_history_negative_capacity_returns_zero() {
    let count = unsafe { acacia_input_read_history(1, 1.0, std::ptr::null_mut(), -1) };
    assert_eq!(count, 0);
}

#[test]
fn read_history_with_payloads_copies_custom_payload() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    {
        let input = world.resource_mut::<InputResource>();
        let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        input.time = 0.1;
        input.intent_log.push(acacia_input::ActionIntent {
            action_id: ActionId(action_id),
            phase: ActionPhase::Performed,
            value: ActionValue::custom(type_id, schema_hash, [9, 8, 7, 6]),
            timestamp: 0.1,
            frame: 1,
            consumed: 0,
        });
    }
    set_world_ptr(&mut world as *mut World);
    let schema_hash = acacia_input_action_value_schema_hash(action_id as u64 + 1);

    let mut payload_required = 0;
    let count = unsafe {
        acacia_input_read_history_with_payloads(
            action_id as u64 + 1,
            1.0,
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut payload_required,
        )
    };
    assert_eq!(count, 1);
    assert_eq!(payload_required, 4);

    let mut entry = FfiIntentEntry {
        action_id: 0,
        phase: FfiActionPhase::WAITING,
        value_type: 0,
        value_f0: 0.0,
        value_f1: 0.0,
        value_f2: 0.0,
        value_f3: 0.0,
        value_f4: 0.0,
        value_f5: 0.0,
        value_f6: 0.0,
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload_offset: -1,
        payload_len: 0,
        timestamp: 0.0,
        frame: 0,
        consumed: 0,
    };
    let mut payload = [0u8; 4];
    let count = unsafe {
        acacia_input_read_history_with_payloads(
            action_id as u64 + 1,
            1.0,
            &mut entry,
            1,
            payload.as_mut_ptr(),
            payload.len() as i32,
            &mut payload_required,
        )
    };
    assert_eq!(count, 1);
    assert_eq!(entry.value_type, 255);
    assert_eq!(entry.custom_type_id, type_id);
    assert_eq!(entry.custom_schema_hash, schema_hash);
    assert_eq!(entry.custom_actuated, 1);
    assert_eq!(entry.payload_offset, 0);
    assert_eq!(entry.payload_len, 4);
    assert_eq!(payload, [9, 8, 7, 6]);

    clear_world_ptr();
}

// --- consume ---

#[test]
fn consume_no_world_returns_error() {
    clear_world_ptr();
    assert_eq!(acacia_input_consume(1, 0), StatusCode::InternalError);
}

#[test]
fn consume_with_world_succeeds() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_consume(1, 0), StatusCode::Ok);
    clear_world_ptr();
}

// --- keyboard ---

#[test]
fn keyboard_is_down_null_returns_false() {
    let result = unsafe { acacia_input_keyboard_is_down(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_down_no_world_returns_false() {
    clear_world_ptr();
    let key = b"Space";
    let result = unsafe { acacia_input_keyboard_is_down(key.as_ptr(), key.len() as i32) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_held_null_returns_false() {
    let result = unsafe { acacia_input_keyboard_is_held(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn keyboard_is_up_null_returns_false() {
    let result = unsafe { acacia_input_keyboard_is_up(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

// --- mouse ---

#[test]
fn mouse_is_down_null_returns_false() {
    let result = unsafe { acacia_input_mouse_is_down(std::ptr::null(), 0) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn mouse_position_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_mouse_position(std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_position_no_world_writes_zero() {
    clear_world_ptr();
    let mut v = FfiVec2 { x: 99.0, y: 99.0 };
    let status = unsafe { acacia_input_mouse_position(&mut v as *mut FfiVec2) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(v.x, 0.0);
    assert_eq!(v.y, 0.0);
}

#[test]
fn mouse_delta_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_mouse_delta(std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_scroll_delta_null_returns_invalid_argument() {
    let status = unsafe { acacia_input_mouse_scroll_delta(std::ptr::null_mut()) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn mouse_locked_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_mouse_locked(), FfiBool::FALSE);
}

#[test]
fn mouse_visible_no_world_returns_true() {
    clear_world_ptr();
    assert_eq!(acacia_input_mouse_visible(), FfiBool::TRUE);
}

// --- gamepad ---

#[test]
fn gamepad_count_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_gamepad_count(), 0);
}

#[test]
fn gamepad_is_connected_negative_index_returns_false() {
    assert_eq!(acacia_input_gamepad_is_connected(-1), FfiBool::FALSE);
}

#[test]
fn gamepad_is_connected_no_world_returns_false() {
    clear_world_ptr();
    assert_eq!(acacia_input_gamepad_is_connected(0), FfiBool::FALSE);
}

#[test]
fn gamepad_name_no_world_returns_zero() {
    clear_world_ptr();
    let len = unsafe { acacia_input_gamepad_name(0, std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
}

#[test]
fn gamepad_model_negative_index_returns_generic() {
    assert_eq!(acacia_input_gamepad_model(-1), FfiGamepadModel::GENERIC);
}

#[test]
fn gamepad_is_down_negative_index_returns_false() {
    let btn = b"South";
    let result = unsafe { acacia_input_gamepad_is_down(-1, btn.as_ptr(), btn.len() as i32) };
    assert_eq!(result, FfiBool::FALSE);
}

#[test]
fn gamepad_axis_negative_index_returns_zero() {
    let axis = b"LeftStickX";
    let result = unsafe { acacia_input_gamepad_axis(-1, axis.as_ptr(), axis.len() as i32) };
    assert_eq!(result, 0.0);
}

// --- system ---

#[test]
fn active_scheme_no_world_returns_zero() {
    clear_world_ptr();
    let len = unsafe { acacia_input_active_scheme(std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
}

#[test]
fn active_scheme_with_world_no_scheme_returns_zero() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let len = unsafe { acacia_input_active_scheme(std::ptr::null_mut(), 0) };
    assert_eq!(len, 0);
    clear_world_ptr();
}

#[test]
fn has_keyboard_returns_true() {
    assert_eq!(acacia_input_has_keyboard(), FfiBool::TRUE);
}

#[test]
fn has_mouse_returns_true() {
    assert_eq!(acacia_input_has_mouse(), FfiBool::TRUE);
}

// --- provider device descriptors ---

#[test]
fn device_descriptors_read_provider_devices_and_controls() {
    let mut world = World::new();
    let mut input = InputResource::new();
    input.set_provider(Box::new(
        acacia_input::provider::MockProvider::with_keyboard_and_mouse(),
    ));
    world.insert_resource(input);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_input_device_count(), 2);
    let keyboard_id = acacia_input_device_id(0);
    assert_ne!(keyboard_id, u32::MAX);

    let mut device_type = [0u8; 32];
    let type_len = unsafe { acacia_input_device_type(keyboard_id, device_type.as_mut_ptr(), 32) };
    assert_eq!(&device_type[..type_len as usize], b"Keyboard");

    let control_count = acacia_input_device_control_count(keyboard_id);
    assert!(control_count > 0);
    let mut control_name = [0u8; 32];
    let control_len =
        unsafe { acacia_input_device_control_name(keyboard_id, 0, control_name.as_mut_ptr(), 32) };
    assert_eq!(&control_name[..control_len as usize], b"Space");
    assert_eq!(acacia_input_device_control_value_kind(keyboard_id, 0), 1);
    assert_eq!(
        acacia_input_device_control_binding_kind(keyboard_id, 0),
        acacia_input::ControlBindingKind::Button.ffi_kind()
    );

    clear_world_ptr();
}

#[test]
fn device_descriptors_report_custom_value_type_id() {
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let mut world = World::new();
    let mut input = InputResource::new();
    input.set_provider(Box::new(StaticProvider {
        devices: vec![acacia_input::provider::DeviceInfo {
            id: DeviceId(7),
            device_type: "XRController",
            name: "XR Left".to_string(),
            controls: vec![acacia_input::provider::ControlInfo::typed(
                "Joint",
                acacia_input::ControlBindingKind::None,
                acacia_input::ActionValueType::Custom("HandJoint".to_string()),
            )],
        }],
    }));
    world.insert_resource(input);
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_input_device_count(), 1);
    assert_eq!(acacia_input_device_control_value_kind(7, 0), 255);
    assert_eq!(acacia_input_device_control_value_type_id(7, 0), type_id);
    assert_eq!(acacia_input_device_control_binding_kind(7, 0), 0);

    clear_world_ptr();
}

#[test]
fn device_descriptor_invalid_indices_return_empty_values() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);

    assert_eq!(acacia_input_device_id(-1), u32::MAX);
    assert_eq!(acacia_input_device_control_count(999), 0);
    assert_eq!(acacia_input_device_control_value_kind(999, 0), 0);
    assert_eq!(acacia_input_device_control_binding_kind(999, 0), 0);
    assert_eq!(acacia_input_device_control_value_type_id(999, 0), 0);

    clear_world_ptr();
}

// --- raw control read ---

#[test]
fn read_control_null_out_returns_invalid_argument() {
    let path = b"Keyboard/Space";
    let status = unsafe {
        acacia_input_read_control(path.as_ptr(), path.len() as i32, std::ptr::null_mut())
    };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn read_control_custom_provider_path_returns_tagged_value() {
    let mut world = setup_world_with_input();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "VRController/Left/Trigger".to_string(),
                value: ActionValue::Axis(0.75),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"VRController/Left/Trigger";
    let mut value = FfiControlValue {
        value_type: 0,
        value_f0: 0.0,
        value_f1: 0.0,
        value_f2: 0.0,
        value_f3: 0.0,
        value_f4: 0.0,
        value_f5: 0.0,
        value_f6: 0.0,
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload_len: 0,
    };
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 2);
    assert!((value.value_f0 - 0.75).abs() < 1e-6);
    assert_eq!(value.value_f1, 0.0);

    clear_world_ptr();
}

#[test]
fn read_control_custom_provider_path_returns_payload() {
    let mut world = setup_world_with_input();
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    let schema_hash;
    {
        let input = world.resource_mut::<InputResource>();
        register_four_byte_custom_schema(input, "HandJoint");
        schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "XRController/Left/Joint".to_string(),
                value: ActionValue::custom(type_id, schema_hash, [5, 6, 7, 8]),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"XRController/Left/Joint";
    let mut value = FfiControlValue {
        value_type: 0,
        value_f0: 0.0,
        value_f1: 0.0,
        value_f2: 0.0,
        value_f3: 0.0,
        value_f4: 0.0,
        value_f5: 0.0,
        value_f6: 0.0,
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload_len: 0,
    };
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 255);
    assert_eq!(value.custom_type_id, type_id);
    assert_eq!(value.custom_schema_hash, schema_hash);
    assert_eq!(value.custom_actuated, 1);
    assert_eq!(value.payload_len, 4);

    let mut payload = [0u8; 4];
    let mut required = -1;
    let status = unsafe {
        acacia_input_read_control_custom(
            path.as_ptr(),
            path.len() as i32,
            type_id,
            schema_hash,
            payload.as_mut_ptr(),
            payload.len() as i32,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 4);
    assert_eq!(payload, [5, 6, 7, 8]);

    clear_world_ptr();
}

#[test]
fn read_control_custom_distinguishes_empty_payload_from_missing_value() {
    let mut world = setup_world_with_input();
    let type_id = acacia_input::custom_value_type_id("Marker");
    let schema_hash;
    {
        let input = world.resource_mut::<InputResource>();
        register_zero_byte_custom_schema(input, "Marker");
        schema_hash = input.action_maps.custom_value_schema_hash(type_id);
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"XRController/Left/Marker";
    let mut required = -1;
    let status = unsafe {
        acacia_input_read_control_custom(
            path.as_ptr(),
            path.len() as i32,
            type_id,
            schema_hash,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::ComponentNotFound);
    assert_eq!(required, 0);

    clear_world_ptr();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "XRController/Left/Marker".to_string(),
                value: ActionValue::custom(type_id, schema_hash, []),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    required = -1;
    let status = unsafe {
        acacia_input_read_control_custom(
            path.as_ptr(),
            path.len() as i32,
            type_id,
            schema_hash,
            std::ptr::null_mut(),
            0,
            &mut required,
        )
    };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(required, 0);

    clear_world_ptr();
}

#[test]
fn read_control_custom_provider_path_returns_vector3() {
    let mut world = setup_world_with_input();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(42),
                control_path: "XRController/Left/Velocity".to_string(),
                value: ActionValue::Vector3([1.0, 2.0, 3.0]),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"XRController/Left/Velocity";
    let mut value = ffi_control_value_none();
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 4);
    assert_eq!(value.value_f0, 1.0);
    assert_eq!(value.value_f1, 2.0);
    assert_eq!(value.value_f2, 3.0);

    clear_world_ptr();
}

#[test]
fn read_control_mouse_scroll_delta_uses_public_control_name() {
    let mut world = setup_world_with_input();
    {
        let input = world.resource_mut::<InputResource>();
        acacia_input::plugin::process_raw_event(
            &RawInputEvent {
                device_id: DeviceId(1),
                control_path: "Mouse/ScrollDelta".to_string(),
                value: ActionValue::Vector2([0.0, 2.0]),
            },
            &mut input.raw_state,
            &mut input.interner,
        );
    }
    set_world_ptr(&mut world as *mut World);

    let path = b"Mouse/ScrollDelta";
    let mut value = FfiControlValue {
        value_type: 0,
        value_f0: 0.0,
        value_f1: 0.0,
        value_f2: 0.0,
        value_f3: 0.0,
        value_f4: 0.0,
        value_f5: 0.0,
        value_f6: 0.0,
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload_len: 0,
    };
    let status = unsafe { acacia_input_read_control(path.as_ptr(), path.len() as i32, &mut value) };
    assert_eq!(status, StatusCode::Ok);
    assert_eq!(value.value_type, 3);
    assert_eq!(value.value_f0, 0.0);
    assert_eq!(value.value_f1, 2.0);

    clear_world_ptr();
}

// --- push/pop context ---

#[test]
fn push_context_null_name_returns_max() {
    let id =
        unsafe { acacia_input_push_context(std::ptr::null(), 0, 0, std::ptr::null(), 0, 0, 0) };
    assert_eq!(id, u32::MAX);
}

#[test]
fn push_context_no_world_returns_max() {
    clear_world_ptr();
    let name = b"test";
    let id = unsafe {
        acacia_input_push_context(
            name.as_ptr(),
            name.len() as i32,
            0,
            std::ptr::null(),
            0,
            0,
            0,
        )
    };
    assert_eq!(id, u32::MAX);
}

#[test]
fn push_pop_context_round_trip() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let name = b"gameplay";
    let maps = b"Gameplay";
    let id = unsafe {
        acacia_input_push_context(
            name.as_ptr(),
            name.len() as i32,
            0,
            maps.as_ptr(),
            maps.len() as i32,
            0,
            0,
        )
    };
    assert_ne!(id, u32::MAX);
    assert_eq!(acacia_input_pop_context(id), StatusCode::Ok);
    clear_world_ptr();
}

#[test]
fn pop_context_no_world_returns_error() {
    clear_world_ptr();
    assert_eq!(acacia_input_pop_context(0), StatusCode::InternalError);
}

#[test]
fn pop_context_unknown_id_returns_invalid() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    assert_eq!(acacia_input_pop_context(999), StatusCode::InvalidArgument);
    clear_world_ptr();
}

// --- context consumer bit ---

#[test]
fn context_consumer_bit_no_world_returns_negative() {
    clear_world_ptr();
    assert_eq!(acacia_input_context_consumer_bit(0), -1);
}

// --- frame ---

#[test]
fn get_frame_number_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_get_frame_number(), 0);
}

#[test]
fn get_frame_timestamp_no_world_returns_zero() {
    clear_world_ptr();
    assert_eq!(acacia_input_get_frame_timestamp(), 0.0);
}

// --- drain events ---

#[test]
fn drain_events_null_ptr_returns_count() {
    clear_world_ptr();
    let count = unsafe { acacia_input_drain_events(std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
}

#[test]
fn drain_events_negative_capacity_returns_zero() {
    let count = unsafe { acacia_input_drain_events(std::ptr::null_mut(), -1) };
    assert_eq!(count, 0);
}

#[test]
fn drain_events_with_payloads_copies_custom_payload() {
    let (mut world, action_id) =
        setup_world_with_typed_value_action("HandJoint", "PassThrough", Some("HandJoint"));
    let type_id = acacia_input::custom_value_type_id("HandJoint");
    {
        let input = world.resource_mut::<InputResource>();
        let schema_hash = input.action_maps.custom_value_schema_hash(type_id);
        input.inject_frame_input(acacia_input::FrameInput {
            frame: 9,
            timestamp: 0.25,
            actions: vec![acacia_input::FrameActionState {
                action_id: ActionId(action_id),
                phase: ActionPhase::Performed,
                value: ActionValue::custom(type_id, schema_hash, [3, 1, 4, 1]),
            }],
        });
        input.poll_tick();
    }
    set_world_ptr(&mut world as *mut World);
    let schema_hash = acacia_input_action_value_schema_hash(action_id as u64 + 1);

    let mut payload_required = 0;
    let count = unsafe {
        acacia_input_drain_events_with_payloads(
            std::ptr::null_mut(),
            0,
            std::ptr::null_mut(),
            0,
            &mut payload_required,
        )
    };
    assert_eq!(count, 1);
    assert_eq!(payload_required, 4);

    let mut event = FfiActionEvent {
        action_id: 0,
        phase: FfiActionPhase::WAITING,
        value_type: 0,
        value_f0: 0.0,
        value_f1: 0.0,
        value_f2: 0.0,
        value_f3: 0.0,
        value_f4: 0.0,
        value_f5: 0.0,
        value_f6: 0.0,
        custom_type_id: 0,
        custom_schema_hash: 0,
        custom_actuated: 0,
        payload_offset: -1,
        payload_len: 0,
        timestamp: 0.0,
        frame: 0,
    };
    let mut payload = [0u8; 4];
    let count = unsafe {
        acacia_input_drain_events_with_payloads(
            &mut event,
            1,
            payload.as_mut_ptr(),
            payload.len() as i32,
            &mut payload_required,
        )
    };
    assert_eq!(count, 1);
    assert_eq!(event.action_id, action_id as u64 + 1);
    assert_eq!(event.value_type, 255);
    assert_eq!(event.custom_type_id, type_id);
    assert_eq!(event.custom_schema_hash, schema_hash);
    assert_eq!(event.custom_actuated, 1);
    assert_eq!(event.payload_offset, 0);
    assert_eq!(event.payload_len, 4);
    assert_eq!(payload, [3, 1, 4, 1]);

    clear_world_ptr();
}

// --- set scheme ---

#[test]
fn set_scheme_changes_active_scheme() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"gamepad";
    let status = unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    assert_eq!(status, StatusCode::Ok);
    let mut buf = [0u8; 64];
    let len = unsafe { acacia_input_active_scheme(buf.as_mut_ptr(), 64) };
    assert_eq!(&buf[..len as usize], b"gamepad");
    clear_world_ptr();
}

#[test]
fn set_scheme_same_value_is_noop() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"gamepad";
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    // Clear the event from the first set
    let input = world.resource_mut::<InputResource>();
    input.pending_scheme_changes.clear();
    set_world_ptr(&mut world as *mut World);
    // Set again with same value
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    let input = world.resource::<InputResource>();
    assert!(input.pending_scheme_changes.is_empty());
    clear_world_ptr();
}

#[test]
fn set_scheme_null_ptr_returns_invalid() {
    let status = unsafe { acacia_input_set_scheme(std::ptr::null(), 5) };
    assert_eq!(status, StatusCode::InvalidArgument);
}

#[test]
fn set_scheme_no_world_returns_error() {
    clear_world_ptr();
    let scheme = b"gamepad";
    let status = unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    assert_eq!(status, StatusCode::InternalError);
}

// --- drain scheme changes ---

#[test]
fn drain_scheme_changes_returns_zero_when_none() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let count = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
    assert_eq!(count, 0);
    clear_world_ptr();
}

#[test]
fn drain_scheme_changes_returns_len_and_copies_name() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"keyboard_mouse";
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    let mut buf = [0u8; 64];
    let len = unsafe { acacia_input_drain_scheme_changes(buf.as_mut_ptr(), 64) };
    assert_eq!(len, 14);
    assert_eq!(&buf[..14], b"keyboard_mouse");
    clear_world_ptr();
}

#[test]
fn drain_scheme_changes_null_buffer_returns_len() {
    let mut world = setup_world_with_input();
    set_world_ptr(&mut world as *mut World);
    let scheme = b"touch";
    unsafe { acacia_input_set_scheme(scheme.as_ptr(), scheme.len() as i32) };
    let len = unsafe { acacia_input_drain_scheme_changes(std::ptr::null_mut(), 0) };
    assert_eq!(len, 5);
    clear_world_ptr();
}
