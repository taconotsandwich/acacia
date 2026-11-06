use super::common::{action_value_to_ffi_control_value, validated_control_value};
use super::helpers::decode_str;
use acacia_input::{ActionValue, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiControlValue, StatusCode};

/// # Safety
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`, or be null.
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
/// `out_required` must point to writable storage.
#[unsafe(no_mangle)]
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
        let value = acacia_input::raw_control::resolve_control_value(
            path,
            &input.raw_state,
            &input.interner,
        );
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

/// # Safety
/// `path_ptr` must point to valid UTF-8 bytes of length `path_len`, and
/// `out_value` must point to writable storage.
#[unsafe(no_mangle)]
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
        let value = acacia_input::raw_control::resolve_control_value(
            path,
            &input.raw_state,
            &input.interner,
        );
        let value = validated_control_value(&input, value);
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
