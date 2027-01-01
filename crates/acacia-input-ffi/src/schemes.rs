#[cfg(feature = "input-maps")]
use super::user_access::{read_user, write_user};
#[cfg(feature = "input-maps")]
use acacia_ffi_abi::{copy_exact, query_out_slice, utf8};
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{StatusCode, report};

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable bytes.
///
/// A negative `out_capacity` is refused with the last error set; a null
/// `out_ptr` is a size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_active_scheme(user_index: i32, out_ptr: *mut u8, out_capacity: i32) -> i32 {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, out_ptr, out_capacity), 0, {
            // SAFETY: C# passes `out_ptr` as `out_capacity` writable bytes, or null to query the length.
            let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                Ok(out) => out,
                Err(err) => {
                    report("out_ptr", err);
                    return 0;
                }
            };
            read_user(user_index, |_input, user| {
                let Some(scheme) = &user.active_scheme else {
                    return 0;
                };
                i32::try_from(copy_exact(out, scheme.as_bytes()).required).unwrap_or(0)
            })
            .unwrap_or(0)
        })
    })
}

/// # Safety
/// `scheme_ptr` points to `scheme_len` readable bytes, or `scheme_len` is 0.
///
/// A negative `scheme_len`, or a null `scheme_ptr` with a nonzero `scheme_len`,
/// is refused with the last error set.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_set_scheme(
    user_index: i32,
    scheme_ptr: *const u8,
    scheme_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        crate::with_input_maps!((user_index, scheme_ptr, scheme_len), StatusCode::Unsupported, {
            // SAFETY: C# passes `scheme_ptr` as `scheme_len` readable UTF-8 bytes.
            let scheme = match unsafe { utf8(scheme_ptr, scheme_len) } {
                Ok(scheme) => scheme,
                Err(err) => return report("scheme_ptr", err),
            };
            write_user(
                user_index,
                acacia_input::InputUserError::InvalidUser,
                |input, user| match input.set_scheme(user, scheme) {
                    Ok(()) => StatusCode::Ok,
                    Err(error) => {
                        set_last_error(&error.to_string());
                        StatusCode::InvalidArgument
                    }
                },
            )
            .unwrap_or_else(|status| status)
        })
    })
}
