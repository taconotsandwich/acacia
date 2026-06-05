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
mod tests {
    use acacia_ecs::world::World;

    use crate::ffi::world_ptr::{clear_world_ptr, set_world_ptr};

    use super::*;

    #[test]
    fn time_elapsed_default() {
        let mut world = World::new();
        world.insert_resource(TimeResource::default());
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_time_get_elapsed(), 0.0);
        clear_world_ptr();
    }

    #[test]
    fn time_delta_time_default() {
        let mut world = World::new();
        world.insert_resource(TimeResource::default());
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_time_get_delta_time(), 0.0);
        clear_world_ptr();
    }

    #[test]
    fn time_fixed_delta_time_default() {
        let mut world = World::new();
        world.insert_resource(TimeResource::default());
        set_world_ptr(&mut world as *mut World);
        let fdt = acacia_time_get_fixed_delta_time();
        assert!((fdt - 1.0 / 60.0).abs() < 1e-6);
        clear_world_ptr();
    }

    #[test]
    fn time_frame_count_default() {
        let mut world = World::new();
        world.insert_resource(TimeResource::default());
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_time_get_frame_count(), 0);
        clear_world_ptr();
    }

    #[test]
    fn time_scale_default() {
        let mut world = World::new();
        world.insert_resource(TimeResource::default());
        set_world_ptr(&mut world as *mut World);
        assert_eq!(acacia_time_get_scale(), 1.0);
        clear_world_ptr();
    }

    #[test]
    fn time_scale_set_and_get() {
        let mut world = World::new();
        world.insert_resource(TimeResource::default());
        set_world_ptr(&mut world as *mut World);
        let status = acacia_time_set_scale(0.5);
        assert_eq!(status, StatusCode::Ok);
        assert_eq!(acacia_time_get_scale(), 0.5);
        clear_world_ptr();
    }

    #[test]
    fn time_no_world_returns_defaults() {
        clear_world_ptr();
        assert_eq!(acacia_time_get_elapsed(), 0.0);
        assert_eq!(acacia_time_get_delta_time(), 0.0);
        let fdt = acacia_time_get_fixed_delta_time();
        assert!((fdt - 1.0 / 60.0).abs() < 1e-6);
        assert_eq!(acacia_time_get_frame_count(), 0);
        assert_eq!(acacia_time_get_scale(), 1.0);
    }

    #[test]
    fn time_set_scale_no_world_returns_error() {
        clear_world_ptr();
        let status = acacia_time_set_scale(2.0);
        assert_eq!(status, StatusCode::InternalError);
    }

    #[test]
    fn time_set_scale_rejects_invalid_values_before_world_access() {
        clear_world_ptr();
        assert_eq!(acacia_time_set_scale(f32::NAN), StatusCode::InvalidArgument);
        assert_eq!(acacia_time_set_scale(-0.1), StatusCode::InvalidArgument);
    }
}
