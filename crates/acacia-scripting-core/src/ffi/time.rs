use crate::error_buffer::set_last_error;
use crate::ffi::access;
use crate::status::StatusCode;
use acacia_script_time::time::TimeResource;

fn read_time<T>(read: impl FnOnce(&TimeResource) -> T) -> T {
    let time = acacia_script_time::time::script_time_snapshot()
        .or_else(|| access::read_resource_optional::<TimeResource, _>(|time| *time).flatten())
        .unwrap_or_default();
    read(&time)
}

/// Get the elapsed time in seconds since engine start.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_elapsed() -> f64 {
    read_time(|time| time.elapsed)
}

/// Get the delta time for the current frame in seconds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_delta_time() -> f32 {
    read_time(|time| time.delta_time)
}

/// Get the fixed delta time in seconds.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_fixed_delta_time() -> f32 {
    read_time(|time| time.fixed_delta_time)
}

/// Get the current frame count.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_frame_count() -> u64 {
    read_time(|time| time.frame_count)
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_fixed_elapsed() -> f64 {
    read_time(|time| time.fixed_elapsed)
}

/// Get the current fixed iteration count. Zero means no fixed clock is installed
/// or no fixed iteration has begun.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_fixed_tick_count() -> u64 {
    fixed_tick_count()
}

/// The current fixed iteration count, as [`acacia_time_get_fixed_tick_count`]
/// reports it.
pub fn fixed_tick_count() -> u64 {
    if let Some(time) = acacia_script_time::time::script_time_snapshot() {
        return time.fixed_tick_count;
    }
    access::read_resource_optional::<acacia_ecs::FixedTimestep, _>(|fixed| fixed.tick_count)
        .flatten()
        .unwrap_or_else(|| read_time(|time| time.fixed_tick_count))
}

/// Get the current time scale.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_get_scale() -> f32 {
    read_time(|time| time.scale)
}

/// Set the time scale.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_time_set_scale(scale: f32) -> StatusCode {
    if !scale.is_finite() || scale < 0.0 {
        set_last_error("time scale must be finite and non-negative");
        return StatusCode::InvalidArgument;
    }

    match access::write_resource::<TimeResource, _>(|time| {
        time.scale = scale;
    }) {
        Ok(()) => StatusCode::Ok,
        Err(_) => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[cfg(test)]
#[path = "../tests/ffi/time/mod.rs"]
mod tests;
