#[cfg(feature = "input-maps")]
use super::common::{action_id_from_ffi, action_id_to_ffi, lookup_action, lookup_action_value_type};
#[cfg(feature = "input-maps")]
use super::user_access::read_user;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::abi::utf8;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::report;

// ---------------------------------------------------------------------------
// Action lookup
// ---------------------------------------------------------------------------

/// # Safety
/// `name_ptr` points to `name_len` readable bytes, or `name_len` is 0.
///
/// A negative `name_len`, or a null `name_ptr` with a nonzero `name_len`, is
/// refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_find_action(user_index: i32, name_ptr: *const u8, name_len: i32) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, name_ptr, name_len), 0, {
            // SAFETY: C# passes `name_ptr` as `name_len` readable UTF-8 bytes.
            let name = match unsafe { utf8(name_ptr, name_len) } {
                Ok(name) => name,
                Err(err) => {
                    report("name_ptr", err);
                    return 0;
                }
            };
            read_user(user_index, |input, _user| match lookup_action(input, name) {
                Some(id) => action_id_to_ffi(id),
                None => 0,
            })
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_action_value_kind(user_index: i32, action_id: u64) -> u8 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), 0, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return 0;
            };
            read_user(user_index, |input, _user| {
                lookup_action_value_type(input, action_id)
                    .map(|value_type| value_type.ffi_kind())
                    .unwrap_or(0)
            })
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_action_value_type_id(user_index: i32, action_id: u64) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), 0, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return 0;
            };
            read_user(user_index, |input, _user| {
                lookup_action_value_type(input, action_id)
                    .map(|value_type| value_type.type_id())
                    .unwrap_or(0)
            })
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_action_value_schema_hash(user_index: i32, action_id: u64) -> u64 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, action_id), 0, {
            let Some(action_id) = action_id_from_ffi(action_id) else {
                return 0;
            };
            read_user(user_index, |input, _user| {
                input.action_maps.action_value_schema_hash(action_id)
            })
            .unwrap_or(0)
        })
    })
}
