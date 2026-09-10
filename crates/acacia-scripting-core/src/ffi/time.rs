use crate::error_buffer::set_last_error;
use crate::ffi::{access, world_ptr::with_world};
use crate::status::StatusCode;
use crate::time::TimeResource;

/// Get the elapsed time in seconds since engine start.
#[no_mangle]
pub extern "C" fn acacia_time_get_elapsed() -> f64 {
    with_world(|world| world.resource::<TimeResource>().elapsed).unwrap_or(0.0)
}

/// Get the delta time for the current frame in seconds.
#[no_mangle]
pub extern "C" fn acacia_time_get_delta_time() -> f32 {
    with_world(|world| world.resource::<TimeResource>().delta_time).unwrap_or(0.0)
}

/// Get the fixed delta time in seconds.
#[no_mangle]
pub extern "C" fn acacia_time_get_fixed_delta_time() -> f32 {
    with_world(|world| world.resource::<TimeResource>().fixed_delta_time).unwrap_or(1.0 / 60.0)
}

/// Get the current frame count.
#[no_mangle]
pub extern "C" fn acacia_time_get_frame_count() -> u64 {
    with_world(|world| world.resource::<TimeResource>().frame_count).unwrap_or(0)
}

/// Get the current fixed iteration count. Zero means no fixed clock is installed
/// or no fixed iteration has begun.
#[no_mangle]
pub extern "C" fn acacia_time_get_fixed_tick_count() -> u64 {
    with_world(|world| {
        world
            .get_resource::<acacia_ecs::FixedTimestep>()
            .map(|fixed| fixed.tick_count)
            .unwrap_or(0)
    })
    .unwrap_or(0)
}

/// Get the current time scale.
#[no_mangle]
pub extern "C" fn acacia_time_get_scale() -> f32 {
    with_world(|world| world.resource::<TimeResource>().scale).unwrap_or(1.0)
}

/// Set the time scale.
#[no_mangle]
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
