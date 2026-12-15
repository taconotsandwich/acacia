#[cfg(feature = "input-maps")]
use super::user_access::write_user;
#[cfg(not(feature = "input-maps"))]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::StatusCode;
#[cfg(feature = "input-maps")]
use acacia_scripting_core::error_buffer::set_last_error;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_rumble(user_index: i32, low: f32, high: f32, duration: f64) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index, low, high, duration), StatusCode::Unsupported, {
            let Ok(duration) = std::time::Duration::try_from_secs_f64(duration) else {
                set_last_error("rumble duration must be finite and nonnegative");
                return StatusCode::InvalidArgument;
            };
            write_user(user_index, |input, user| {
                match input.rumble(user, low, high, duration) {
                    Ok(()) => StatusCode::Ok,
                    Err(error) => {
                        set_last_error(&error.to_string());
                        StatusCode::InvalidArgument
                    }
                }
            })
            .unwrap_or_else(|status| status)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_input_user_stop_rumble(user_index: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        crate::with_input_maps!((user_index), StatusCode::Unsupported, {
            write_user(user_index, |input, user| match input.stop_rumble(user) {
                Ok(()) => StatusCode::Ok,
                Err(error) => {
                    set_last_error(&error.to_string());
                    StatusCode::InvalidHandle
                }
            })
            .unwrap_or_else(|status| status)
        })
    })
}
