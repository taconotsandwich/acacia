use super::common::{
    action_id_from_ffi, action_value_to_ffi_control_value, custom_payload_matches_action,
    ffi_control_value_none, validated_action_value,
};
use super::user_access::read_user;
use acacia_input::ActionValue;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiControlValue, FfiVec2, StatusCode};

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_is_pressed(user_index: i32, action_id: u64) -> FfiBool {
    read_user(user_index, |_, user| {
        FfiBool::from(
            action_id_from_ffi(action_id).is_some_and(|action| user.intent_log.is_pressed(action)),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_pressed(user_index: i32, action_id: u64) -> FfiBool {
    read_user(user_index, |input, user| {
        FfiBool::from(
            action_id_from_ffi(action_id)
                .is_some_and(|action| user.intent_log.was_pressed_this_frame(action, input.frame)),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_released(user_index: i32, action_id: u64) -> FfiBool {
    read_user(user_index, |input, user| {
        FfiBool::from(
            action_id_from_ffi(action_id)
                .is_some_and(|action| user.intent_log.was_released_this_frame(action, input.frame)),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_performed(user_index: i32, action_id: u64) -> FfiBool {
    read_user(user_index, |input, user| {
        FfiBool::from(action_id_from_ffi(action_id).is_some_and(|action| {
            user.intent_log
                .was_performed_this_frame(action, input.frame)
        }))
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_value` points to a writable float, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_get_value(
    user_index: i32,
    action_id: u64,
    out_value: *mut f32,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_value = 0.0 };
    read_user(user_index, |_, user| {
        if let Some(action) = action_id_from_ffi(action_id) {
            unsafe { *out_value = user.intent_log.current_value(action).as_f32() };
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_value_bool(user_index: i32, action_id: u64) -> FfiBool {
    read_user(user_index, |_, user| {
        FfiBool::from(
            action_id_from_ffi(action_id)
                .is_some_and(|action| user.intent_log.current_value(action).as_bool()),
        )
    })
    .unwrap_or(FfiBool::FALSE)
}

/// # Safety
/// `out_value` points to a writable vector, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_get_value_vec2(
    user_index: i32,
    action_id: u64,
    out_value: *mut FfiVec2,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_value = FfiVec2 { x: 0.0, y: 0.0 } };
    read_user(user_index, |_, user| {
        if let Some(action) = action_id_from_ffi(action_id) {
            let [x, y] = user.intent_log.current_value(action).as_vec2();
            unsafe { *out_value = FfiVec2 { x, y } };
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// # Safety
/// `out_value` points to writable tagged-value storage, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_get_value_tagged(
    user_index: i32,
    action_id: u64,
    out_value: *mut FfiControlValue,
) -> StatusCode {
    if out_value.is_null() {
        return StatusCode::InvalidArgument;
    }
    unsafe { *out_value = ffi_control_value_none() };
    read_user(user_index, |input, user| {
        if let Some(action) = action_id_from_ffi(action_id) {
            let value =
                validated_action_value(input, action, user.intent_log.current_value(action));
            unsafe { *out_value = action_value_to_ffi_control_value(&value) };
        }
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

/// # Safety
/// `out_ptr` points to writable bytes of `out_capacity`, or is null.
/// `out_required` points to writable count storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_get_value_custom(
    user_index: i32,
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
    read_user(user_index, |input, user| {
        let Some(action) = action_id_from_ffi(action_id) else {
            set_last_error("invalid action id");
            return StatusCode::InvalidArgument;
        };
        let ActionValue::Custom {
            type_id: actual_type,
            schema_hash: actual_hash,
            bytes,
            ..
        } = user.intent_log.current_value(action)
        else {
            return StatusCode::ComponentNotFound;
        };
        if actual_type != type_id
            || actual_hash != schema_hash
            || !custom_payload_matches_action(input, action, actual_type, actual_hash, &bytes)
        {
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
    })
    .unwrap_or_else(|status| status)
}
