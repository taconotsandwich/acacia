use super::common::{action_value_to_ffi_control_value, validated_control_value};
use acacia_input::{ActionValue, InputResource};
use acacia_scripting_core::abi::{Out, copy_exact, query_out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::read_world as with_world;
use acacia_scripting_core::{FfiControlValue, StatusCode, report};

/// # Safety
/// `path_ptr` points to `path_len` readable bytes, or `path_len` is 0, and
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` or `path_len`, or a null `path_ptr` with a nonzero
/// `path_len`, is refused with the last error set; a null `out_ptr` is a size
/// query.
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
    let out_required = match required(out_required) {
        Ok(out) => out,
        Err(err) => return report("out_required", err),
    };
    // A null buffer is a size query; a non-null one must hold the whole payload.
    let size_query = out_ptr.is_null();
    // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the size.
    let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
        Ok(out) => out,
        Err(err) => return report("out_ptr", err),
    };
    out_required.write(0);
    // SAFETY: C# passes `path_ptr` as `path_len` readable UTF-8 bytes.
    let path = match unsafe { utf8(path_ptr, path_len) } {
        Ok(path) => path,
        Err(err) => return report("path_ptr", err),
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
}

/// # Safety
/// `path_ptr` points to `path_len` readable bytes, or `path_len` is 0.
///
/// A negative `path_len`, or a null `path_ptr` with a nonzero `path_len`, is
/// refused with the last error set.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_read_control(
    path_ptr: *const u8,
    path_len: i32,
    out_value: Out<'_, FfiControlValue>,
) -> StatusCode {
    let out_value = match required(out_value) {
        Ok(out) => out,
        Err(err) => return report("out_value", err),
    };
    // SAFETY: C# passes `path_ptr` as `path_len` readable UTF-8 bytes.
    let path = match unsafe { utf8(path_ptr, path_len) } {
        Ok(path) => path,
        Err(err) => return report("path_ptr", err),
    };

    match with_world(|world| {
        let input = world.resource::<InputResource>();
        let value = acacia_input::raw_control::resolve_control_value(
            path,
            &input.raw_state,
            &input.interner,
        );
        let value = validated_control_value(&input, value);
        out_value.write(action_value_to_ffi_control_value(&value));
        StatusCode::Ok
    }) {
        Some(status) => status,
        None => {
            out_value.write(action_value_to_ffi_control_value(&ActionValue::default()));
            StatusCode::Ok
        }
    }
}
