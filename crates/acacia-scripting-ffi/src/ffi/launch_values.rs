use acacia_app::{LaunchValueError, LaunchValues};
use acacia_ffi_abi::{copy_exact, query_out_slice, utf8};
use acacia_scripting_core::checked_write::{read_resource_with, write_resource};
use acacia_scripting_core::ffi::access::with_world_status;
use acacia_scripting_core::{StatusCode, report};

use super::asset::FFI_ERROR_I32;

/// A read of a key that has no value.
const NO_VALUE: i32 = -1;

const OVERLAY_KEY: &str = "launch_values";
const MISSING: &str = "LaunchValues resource not found";

/// Get the value of a launch key.
///
/// Returns the value's UTF-8 byte length, 0 for a value set to the empty
/// string. If `out_buf` is null or shorter than that, no bytes are written.
/// Returns -1 when the key has no value, is not a valid launch key, or the
/// world has no `LaunchValues`, or `i32::MIN` with the last error set when the
/// call itself fails.
///
/// # Safety
///
/// `key_ptr` points to `key_len` readable bytes, or `key_len` is 0. `out_buf`
/// is null or points to `buf_len` writable bytes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_launch_values_get(
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
) -> i32 {
    // `guard` answers a panic with -1, which a caller reads as "no value".
    acacia_ffi_abi::guard_or(
        || FFI_ERROR_I32,
        || {
            // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
            let key = match unsafe { utf8(key_ptr, key_len) } {
                Ok(key) => key,
                Err(err) => {
                    report("key_ptr", err);
                    return FFI_ERROR_I32;
                }
            };
            // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null
            // to query the length.
            let out = match unsafe { query_out_slice(out_buf, buf_len) } {
                Ok(out) => out,
                Err(err) => {
                    report("out_buf", err);
                    return FFI_ERROR_I32;
                }
            };
            with_world_status(|world| Ok(world.get_resource::<LaunchValues>().is_some()))
                .and_then(|present| {
                    present
                        .then(|| {
                            read_resource_with(OVERLAY_KEY, MISSING, |values: &LaunchValues| {
                                values
                                    .get(key)
                                    .map_or(NO_VALUE, |value| copy_exact(out, value.as_bytes()).required as i32)
                            })
                        })
                        .transpose()
                })
                .map_or(FFI_ERROR_I32, |length| length.unwrap_or(NO_VALUE))
        },
    )
}

/// Set a launch value and queue it for the host to print.
///
/// Returns `InvalidArgument` for a key that is not a valid launch key and for
/// a value holding a control character, and `InternalError` when the world has
/// no `LaunchValues`. The last error never holds the value, because a value
/// can be a secret.
///
/// # Safety
///
/// `key_ptr` points to `key_len` readable bytes and `value_ptr` to `value_len`,
/// or that length is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_launch_values_publish(
    key_ptr: *const u8,
    key_len: i32,
    value_ptr: *const u8,
    value_len: i32,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        // SAFETY: C# passes `key_ptr` as `key_len` readable UTF-8 bytes.
        let key = match unsafe { utf8(key_ptr, key_len) } {
            Ok(key) => key,
            Err(err) => return report("key_ptr", err),
        };
        // SAFETY: C# passes `value_ptr` as `value_len` readable UTF-8 bytes.
        let value = match unsafe { utf8(value_ptr, value_len) } {
            Ok(value) => value,
            Err(err) => return report("value_ptr", err),
        };
        write_resource::<LaunchValues, _, LaunchValueError>(
            OVERLAY_KEY,
            MISSING,
            |_| {
                LaunchValues::default()
                    .publish(key, value)
                    .map(|()| (key.to_owned(), value.to_owned()))
            },
            |values, (key, value): (String, String)| {
                values
                    .publish(&key, value)
                    .expect("the check published the same key and value");
            },
        )
    })
}

#[cfg(test)]
#[path = "../tests/ffi/launch_values/mod.rs"]
mod tests;
