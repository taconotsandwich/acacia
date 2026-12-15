#[cfg(feature = "input-maps")]
use super::user_access::{read_user, write_user};
#[cfg(feature = "input-maps")]
use acacia_input::{DeviceId, InputResource, InputUserError};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::abi::query_out_slice;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::{FfiBool, StatusCode};
#[cfg(feature = "input-maps")]
use acacia_scripting_core::{FfiBool, StatusCode, report};

#[cfg(feature = "input-maps")]
fn user_error(error: InputUserError) -> StatusCode {
    set_last_error(&error.to_string());
    match error {
        InputUserError::InvalidUser | InputUserError::DisconnectedDevice => StatusCode::InvalidHandle,
        InputUserError::IndicesExhausted => StatusCode::PoolFull,
        InputUserError::PrimaryRemoval | InputUserError::UndeclaredScheme => StatusCode::InvalidArgument,
    }
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_count() -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((), 0, {
            read_resource::<InputResource, _>(|input| i32::try_from(input.users().count()).unwrap_or(0)).unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_is_valid(user_index: i32) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index), FfiBool::FALSE, {
            FfiBool::from(read_user(user_index, |_, _| ()).is_ok())
        })
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable indices.
///
/// A negative `out_capacity`, or a misaligned `out_ptr` with a nonzero
/// `out_capacity`, is refused with the last error set; a null `out_ptr` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_user_indices(out_ptr: *mut i32, out_capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((out_ptr, out_capacity), 0, {
            // SAFETY: C# passes `out_ptr` as `out_capacity` writable indices, or null to query the count.
            let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                Ok(out) => out,
                Err(err) => {
                    report("out_ptr", err);
                    return 0;
                }
            };
            read_resource::<InputResource, _>(|input| {
                let indices = input.users().filter_map(|user| user.index()).collect::<Vec<_>>();
                let Ok(count) = i32::try_from(indices.len()) else {
                    return 0;
                };
                for (slot, index) in out.iter_mut().zip(&indices) {
                    slot.write(*index as i32);
                }
                count
            })
            .unwrap_or(0)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_add_user() -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((), -1, {
            write_resource::<InputResource, _>(|input| {
                input.add_user().map_or_else(
                    |error| {
                        user_error(error);
                        -1
                    },
                    |user| user.index().expect("allocated user has an index") as i32,
                )
            })
            .unwrap_or_else(|_| {
                set_last_error("input resource is unavailable");
                -1
            })
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_remove_user(user_index: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index), StatusCode::Unsupported, {
            write_user(user_index, |input, user| {
                input.remove_user(user).map_or_else(user_error, |()| StatusCode::Ok)
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_pair_device(user_index: i32, device_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, device_id), StatusCode::Unsupported, {
            write_user(user_index, |input, user| {
                input
                    .pair(user, DeviceId(device_id))
                    .map_or_else(user_error, |()| StatusCode::Ok)
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_unpair_device(user_index: i32, device_id: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, device_id), StatusCode::Unsupported, {
            write_user(user_index, |input, user| {
                input
                    .unpair(user, DeviceId(device_id))
                    .map_or_else(user_error, |()| StatusCode::Ok)
            })
            .unwrap_or_else(|status| status)
        })
    })
}

/// # Safety
/// `out_ptr` is null or points to `out_capacity` writable device handles.
///
/// A negative `out_capacity`, or a misaligned `out_ptr` with a nonzero
/// `out_capacity`, is refused with the last error set; a null `out_ptr` is a
/// size query.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_paired_devices(user_index: i32, out_ptr: *mut u32, out_capacity: i32) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, out_ptr, out_capacity), 0, {
            // SAFETY: C# passes `out_ptr` as `out_capacity` writable device handles, or null to query the count.
            let out = match unsafe { query_out_slice(out_ptr, out_capacity) } {
                Ok(out) => out,
                Err(err) => {
                    report("out_ptr", err);
                    return 0;
                }
            };
            read_user(user_index, |_, user| {
                let devices = user.paired_devices().collect::<Vec<_>>();
                let Ok(count) = i32::try_from(devices.len()) else {
                    return 0;
                };
                for (slot, device) in out.iter_mut().zip(&devices) {
                    slot.write(device.0);
                }
                count
            })
            .unwrap_or(0)
        })
    })
}
