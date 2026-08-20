use super::common::{
    action_id_from_ffi, action_value_to_ffi_control_value, custom_payload_matches_action,
    ffi_control_value_none, validated_action_value,
};
use acacia_input::{ActionValue, InputResource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiBool, FfiControlValue, FfiVec2, StatusCode};

// ---------------------------------------------------------------------------
// Action state queries
// ---------------------------------------------------------------------------

#[no_mangle]
pub extern "C" fn acacia_input_is_pressed(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(input.intent_log.is_pressed(action_id, None))
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_pressed(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(
            input
                .intent_log
                .was_pressed_this_frame(action_id, input.frame, None),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_released(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(
            input
                .intent_log
                .was_released_this_frame(action_id, input.frame, None),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[no_mangle]
pub extern "C" fn acacia_input_was_performed(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        FfiBool::from(
            input
                .intent_log
                .was_performed_this_frame(action_id, input.frame, None),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_value` must point to a valid writable `f32`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value(action_id: u64, out_value: *mut f32) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        unsafe { *out_value = 0.0 };
        return StatusCode::Ok;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let val = input.intent_log.current_value(action_id, None);
        unsafe { *out_value = val.as_f32() };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out_value = 0.0 };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// No pointer parameters; safe to call from any context.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_bool(action_id: u64) -> FfiBool {
    let Some(action_id) = action_id_from_ffi(action_id) else {
        return FfiBool::FALSE;
    };
    with_world(|world| {
        let input = world.resource::<InputResource>();
        let val = input.intent_log.current_value(action_id, None);
        FfiBool::from(val.as_bool())
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_value` must point to a valid writable `FfiVec2`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_vec2(
    action_id: u64,
    out_value: *mut FfiVec2,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        unsafe { *out_value = FfiVec2 { x: 0.0, y: 0.0 } };
        return StatusCode::Ok;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let val = input.intent_log.current_value(action_id, None);
        let v = val.as_vec2();
        unsafe { *out_value = FfiVec2 { x: v[0], y: v[1] } };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out_value = FfiVec2 { x: 0.0, y: 0.0 } };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out_value` must point to a valid writable `FfiControlValue`, or be null.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_tagged(
    action_id: u64,
    out_value: *mut FfiControlValue,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    let Some(action_id) = action_id_from_ffi(action_id) else {
        unsafe { *out_value = ffi_control_value_none() };
        return StatusCode::Ok;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value = input.intent_log.current_value(action_id, None);
        let value = validated_action_value(&input, action_id, value);
        unsafe { *out_value = action_value_to_ffi_control_value(&value) };
        StatusCode::Ok
    }) {
        Some(s) => s,
        None => {
            unsafe { *out_value = ffi_control_value_none() };
            StatusCode::Ok
        }
    }
}

/// # Safety
/// `out_ptr` must point to a writable byte buffer of `out_capacity`, or be null.
/// `out_required` must point to writable storage.
#[no_mangle]
pub unsafe extern "C" fn acacia_input_get_value_custom(
    action_id: u64,
    type_id: u64,
    schema_hash: u64,
    out_ptr: *mut u8,
    out_capacity: i32,
    out_required: *mut i32,
) -> StatusCode {
    if out_required.is_null() || out_capacity < 0 {
        set_last_error("invalid custom input output argument");
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_required = 0 };
    let Some(action_id) = action_id_from_ffi(action_id) else {
        set_last_error("invalid action id");
        return StatusCode::InvalidArgument;
    };
    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value = input.intent_log.current_value(action_id, None);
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
        if !custom_payload_matches_action(
            &input,
            action_id,
            value_type_id,
            value_schema_hash,
            &bytes,
        ) {
            return StatusCode::ComponentNotFound;
        }
        let Ok(required) = i32::try_from(bytes.len()) else {
            set_last_error("custom input payload is too large for FFI");
            return StatusCode::InternalError;
        };
        unsafe { *out_required = required };
        if !out_ptr.is_null() {
            if out_capacity as usize >= bytes.len() {
                if !bytes.is_empty() {
                    unsafe { std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_ptr, bytes.len()) };
                }
            } else {
                set_last_error("custom input output buffer is too small");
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
