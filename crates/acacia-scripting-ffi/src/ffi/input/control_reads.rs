use super::helpers::decode_str;
use super::{action_value_to_ffi_control_value, validated_control_value};
use acacia_input::{ActionValue, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiControlValue, StatusCode};

/// # Safety
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`, or be null.
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
/// `out_required` must point to writable storage.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_read_control_custom(
    path_ptr: *const u8,
    path_len: i32,
    type_id: u64,
    schema_hash: u64,
    out_ptr: *mut u8,
    out_capacity: i32,
    out_required: *mut i32,
) -> StatusCode {
    if out_required.is_null() || out_capacity < 0 {
        set_last_error("invalid custom control output argument");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_required = 0 };
    let Some(path) = (unsafe { decode_str(path_ptr, path_len) }) else {
        set_last_error("invalid control path string");
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value =
            acacia_input::mapping::resolve_control_value(path, &input.raw_state, &input.interner);
        let value = input.action_maps.normalize_action_value(value);
        let ActionValue::Custom {
            type_id: value_type_id,
            schema_hash: value_schema_hash,
            actuated: _,
            actuation_amount: _,
            bytes,
        } = value
        else {
            return StatusCode::ComponentNotFound;
        };
        if value_type_id != type_id || value_schema_hash != schema_hash {
            return StatusCode::ComponentNotFound;
        }
        if !input
            .action_maps
            .validate_custom_payload(value_type_id, value_schema_hash, &bytes)
        {
            return StatusCode::ComponentNotFound;
        }
        let Ok(required) = i32::try_from(bytes.len()) else {
            set_last_error("custom control payload is too large for FFI");
            return StatusCode::InternalError;
        };
        unsafe { *out_required = required };
        if !out_ptr.is_null() {
            if out_capacity as usize >= bytes.len() {
                if !bytes.is_empty() {
                    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len()) };
                }
            } else {
                set_last_error("custom control output buffer is too small");
                return StatusCode::InvalidArgument;
            }
        }
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

mod action_history;

pub use action_history::{
    acacia_input_consume, acacia_input_get_phase, acacia_input_phase_duration,
    acacia_input_press_count, acacia_input_read_history, acacia_input_read_history_with_payloads,
    acacia_input_was_performed_within, acacia_input_was_released_within,
};

mod raw_keyboard;

pub use raw_keyboard::{
    acacia_input_keyboard_is_down, acacia_input_keyboard_is_held, acacia_input_keyboard_is_up,
    acacia_input_keyboard_text,
};

mod raw_mouse;

pub use raw_mouse::{
    acacia_input_mouse_delta, acacia_input_mouse_is_down, acacia_input_mouse_is_held,
    acacia_input_mouse_is_up, acacia_input_mouse_locked, acacia_input_mouse_position,
    acacia_input_mouse_scroll_delta, acacia_input_mouse_visible,
};

mod raw_gamepad;

pub use raw_gamepad::{
    acacia_input_gamepad_axis, acacia_input_gamepad_count, acacia_input_gamepad_is_connected,
    acacia_input_gamepad_is_down, acacia_input_gamepad_is_held, acacia_input_gamepad_is_up,
    acacia_input_gamepad_model, acacia_input_gamepad_name,
};

mod device_inventory;

pub use device_inventory::{
    acacia_input_device_control_binding_kind, acacia_input_device_control_count,
    acacia_input_device_control_name, acacia_input_device_control_value_kind,
    acacia_input_device_control_value_schema_hash, acacia_input_device_control_value_type_id,
    acacia_input_device_count, acacia_input_device_id, acacia_input_device_name,
    acacia_input_device_type,
};

/// # Safety
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`, and
/// `out_value` must point to writable storage.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_read_control(
    path_ptr: *const u8,
    path_len: i32,
    out_value: *mut FfiControlValue,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(path) = (unsafe { decode_str(path_ptr, path_len) }) else {
        set_last_error("invalid control path string");
        return StatusCode::InvalidArgument;
    };

    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value =
            acacia_input::mapping::resolve_control_value(path, &input.raw_state, &input.interner);
        let value = validated_control_value(input, value);
        unsafe { *out_value = action_value_to_ffi_control_value(&value) };
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            unsafe { *out_value = action_value_to_ffi_control_value(&ActionValue::default()) };
            StatusCode::Ok
        }
    }
}
