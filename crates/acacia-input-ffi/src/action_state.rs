#[cfg(feature = "input-maps")]
use super::common::{
    action_id_from_ffi, action_value_to_ffi_control_value, custom_payload_matches_action, ffi_control_value_none,
    validated_action_value,
};
#[cfg(feature = "input-maps")]
use super::user_access::read_user;
use crate::ffi_types::FfiControlValue;
#[cfg(feature = "input-maps")]
use acacia_input::ActionValue;
use acacia_scripting_core::abi::Out;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::abi::{ArgError, copy_exact, query_out_slice};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::report;
use acacia_scripting_core::{FfiBool, FfiVec2, StatusCode};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_is_pressed(user_index: i32, action_id: u64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), FfiBool::FALSE, {
            read_user(user_index, |_, user| {
                FfiBool::from(action_id_from_ffi(action_id).is_some_and(|action| user.intent_log.is_pressed(action)))
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_pressed(user_index: i32, action_id: u64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), FfiBool::FALSE, {
            read_user(user_index, |input, user| {
                FfiBool::from(
                    action_id_from_ffi(action_id)
                        .is_some_and(|action| user.intent_log.was_pressed_this_frame(action, input.frame)),
                )
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_released(user_index: i32, action_id: u64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), FfiBool::FALSE, {
            read_user(user_index, |input, user| {
                FfiBool::from(
                    action_id_from_ffi(action_id)
                        .is_some_and(|action| user.intent_log.was_released_this_frame(action, input.frame)),
                )
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_was_performed(user_index: i32, action_id: u64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), FfiBool::FALSE, {
            read_user(user_index, |input, user| {
                FfiBool::from(
                    action_id_from_ffi(action_id)
                        .is_some_and(|action| user.intent_log.was_performed_this_frame(action, input.frame)),
                )
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_value(user_index: i32, action_id: u64, out_value: Out<'_, f32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, out_value), StatusCode::Unsupported, {
            if out_value.is_null() {
                return report("out_value", ArgError::Null { len: None });
            }
            let mut out_value = out_value;
            out_value.reborrow().write(0.0);
            read_user(user_index, |_, user| {
                if let Some(action) = action_id_from_ffi(action_id) {
                    out_value.write(user.intent_log.current_value(action).as_f32());
                }
                StatusCode::Ok
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_value_bool(user_index: i32, action_id: u64) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), FfiBool::FALSE, {
            read_user(user_index, |_, user| {
                FfiBool::from(
                    action_id_from_ffi(action_id).is_some_and(|action| user.intent_log.current_value(action).as_bool()),
                )
            })
            .unwrap_or(FfiBool::FALSE)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_value_vec2(
    user_index: i32,
    action_id: u64,
    out_value: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, out_value), StatusCode::Unsupported, {
            if out_value.is_null() {
                return report("out_value", ArgError::Null { len: None });
            }
            let mut out_value = out_value;
            out_value.reborrow().write(FfiVec2 { x: 0.0, y: 0.0 });
            read_user(user_index, |_, user| {
                if let Some(action) = action_id_from_ffi(action_id) {
                    let [x, y] = user.intent_log.current_value(action).as_vec2();
                    out_value.write(FfiVec2 { x, y });
                }
                StatusCode::Ok
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_get_value_tagged(
    user_index: i32,
    action_id: u64,
    out_value: Out<'_, FfiControlValue>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id, out_value), StatusCode::Unsupported, {
            if out_value.is_null() {
                return report("out_value", ArgError::Null { len: None });
            }
            let mut out_value = out_value;
            out_value.reborrow().write(ffi_control_value_none());
            read_user(user_index, |input, user| {
                if let Some(action) = action_id_from_ffi(action_id) {
                    let value = validated_action_value(input, action, user.intent_log.current_value(action));
                    out_value.write(action_value_to_ffi_control_value(&value));
                }
                StatusCode::Ok
            })
            .unwrap_or_else(|status| status)
        })
    })
}

/// # Safety
/// `out_ptr` points to writable bytes of `out_capacity`, or is null.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_get_value_custom(
    user_index: i32,
    action_id: u64,
    type_id: u64,
    schema_hash: u64,
    out_ptr: *mut u8,
    out_capacity: i32,
    out_required: Out<'_, i32>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!(
            (
                user_index,
                action_id,
                type_id,
                schema_hash,
                out_ptr,
                out_capacity,
                out_required
            ),
            StatusCode::Unsupported,
            {
                if out_required.is_null() {
                    return report("out_required", ArgError::Null { len: None });
                }
                // A null buffer is a size query; a non-null one must hold the whole payload.
                let size_query = out_ptr.is_null();
                // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the size.
                let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                    Ok(out) => out,
                    Err(err) => return report("out_ptr", err),
                };
                let mut out_required = out_required;
                out_required.reborrow().write(0);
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
                    out_required.write(required);
                    if !size_query && !copy_exact(out, &bytes).is_complete() {
                        set_last_error("custom input output buffer is too small");
                        return StatusCode::InvalidArgument;
                    }
                    StatusCode::Ok
                })
                .unwrap_or_else(|status| status)
            }
        )
    })
}
