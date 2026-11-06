use super::user_access::{read_user, write_user};
use acacia_input::{DeviceId, InputResource, InputUserError};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource, write_resource};
use acacia_scripting_core::{FfiBool, StatusCode};

fn user_error(error: InputUserError) -> StatusCode {
    set_last_error(&error.to_string());
    match error {
        InputUserError::InvalidUser | InputUserError::DisconnectedDevice => {
            StatusCode::InvalidHandle
        }
        InputUserError::IndicesExhausted => StatusCode::PoolFull,
        InputUserError::PrimaryRemoval | InputUserError::UndeclaredScheme => {
            StatusCode::InvalidArgument
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_count() -> i32 {
    read_resource::<InputResource, _>(|input| i32::try_from(input.users().count()).unwrap_or(0))
        .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_is_valid(user_index: i32) -> FfiBool {
    FfiBool::from(read_user(user_index, |_, _| ()).is_ok())
}

/// # Safety
/// `out_ptr` points to writable indices of `out_capacity`, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_user_indices(out_ptr: *mut i32, out_capacity: i32) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    read_resource::<InputResource, _>(|input| {
        let indices = input
            .users()
            .filter_map(|user| user.index())
            .collect::<Vec<_>>();
        let Ok(count) = i32::try_from(indices.len()) else {
            return 0;
        };
        if !out_ptr.is_null() {
            for (offset, index) in indices.iter().take(out_capacity as usize).enumerate() {
                unsafe { *out_ptr.add(offset) = *index as i32 };
            }
        }
        count
    })
    .unwrap_or(0)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_add_user() -> i32 {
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
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_remove_user(user_index: i32) -> StatusCode {
    write_user(user_index, |input, user| {
        input
            .remove_user(user)
            .map_or_else(user_error, |()| StatusCode::Ok)
    })
    .unwrap_or_else(|status| status)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_pair_device(user_index: i32, device_id: u32) -> StatusCode {
    write_user(user_index, |input, user| {
        input
            .pair(user, DeviceId(device_id))
            .map_or_else(user_error, |()| StatusCode::Ok)
    })
    .unwrap_or_else(|status| status)
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_unpair_device(user_index: i32, device_id: u32) -> StatusCode {
    write_user(user_index, |input, user| {
        input
            .unpair(user, DeviceId(device_id))
            .map_or_else(user_error, |()| StatusCode::Ok)
    })
    .unwrap_or_else(|status| status)
}

/// # Safety
/// `out_ptr` points to writable device handles of `out_capacity`, or is null.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_input_paired_devices(
    user_index: i32,
    out_ptr: *mut u32,
    out_capacity: i32,
) -> i32 {
    if out_capacity < 0 {
        return 0;
    }
    read_user(user_index, |_, user| {
        let devices = user.paired_devices().collect::<Vec<_>>();
        let Ok(count) = i32::try_from(devices.len()) else {
            return 0;
        };
        if !out_ptr.is_null() {
            for (offset, device) in devices.iter().take(out_capacity as usize).enumerate() {
                unsafe { *out_ptr.add(offset) = device.0 };
            }
        }
        count
    })
    .unwrap_or(0)
}
