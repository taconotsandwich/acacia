use super::common::{action_value_to_ffi_control_value, validated_control_value};
use crate::ffi_types::FfiControlValue;
use acacia_ffi_abi::{ArgError, Out, copy_exact, query_out_slice, utf8};
use acacia_input::InputValue;
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{StatusCode, report};

/// # Safety
/// `path_ptr` points to `path_len` readable bytes, or `path_len` is 0, and
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` or `path_len`, or a null `path_ptr` with a nonzero
/// `path_len`, is refused with the last error set; a null `out_ptr` is a size
/// query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_control_custom(
    path_ptr: *const u8,
    path_len: i32,
    type_id: u64,
    schema_hash: u64,
    out_ptr: *mut u8,
    out_capacity: i32,
    out_required: Out<'_, i32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
        // SAFETY: C# passes `path_ptr` as `path_len` readable UTF-8 bytes.
        let path = match unsafe { utf8(path_ptr, path_len) } {
            Ok(path) => path,
            Err(err) => return report("path_ptr", err),
        };

        match with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let value = acacia_input::raw_control::resolve_control_value(path, &input.raw_state, &input.interner);
            let value = validated_control_value(input, value);
            let InputValue::Custom {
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
            let Ok(required) = i32::try_from(bytes.len()) else {
                set_last_error("custom control payload is too large for FFI");
                return StatusCode::InternalError;
            };
            out_required.write(required);
            if !size_query && !copy_exact(out, &bytes).is_complete() {
                set_last_error("custom control output buffer is too small");
                return StatusCode::InvalidArgument;
            }
            StatusCode::Ok
        }) {
            Some(status) => status,
            None => {
                set_last_error("no world pointer set");
                StatusCode::InternalError
            }
        }
    })
}

/// # Safety
/// `path_ptr` points to `path_len` readable bytes, or `path_len` is 0.
///
/// A negative `path_len`, or a null `path_ptr` with a nonzero `path_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_control(
    path_ptr: *const u8,
    path_len: i32,
    out_value: Out<'_, FfiControlValue>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_value.is_null() {
            return report("out_value", ArgError::Null { len: None });
        }
        // SAFETY: C# passes `path_ptr` as `path_len` readable UTF-8 bytes.
        let path = match unsafe { utf8(path_ptr, path_len) } {
            Ok(path) => path,
            Err(err) => return report("path_ptr", err),
        };

        let value = with_world(|world| {
            let input_res = world.resource::<acacia_input::Input>();
            let input = acacia_input::engine::InputState::of(&input_res);
            let value = acacia_input::raw_control::resolve_control_value(path, &input.raw_state, &input.interner);
            validated_control_value(input, value)
        })
        .unwrap_or_default();
        out_value.write(action_value_to_ffi_control_value(&value));
        StatusCode::Ok
    })
}
