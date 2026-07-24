use acacia_navigation::{NavDebugConfig, NavDebugFlags};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_world as with_world, write_world as with_world_mut};
use acacia_scripting_core::StatusCode;

#[no_mangle]
pub extern "C" fn acacia_nav_debug_set_enabled(enabled: u8) -> StatusCode {
    match with_world_mut(|world| match world.get_resource_mut::<NavDebugConfig>() {
        Some(config) => {
            config.enabled = enabled != 0;
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_nav_debug_set_flags(flags: u32) -> StatusCode {
    match with_world_mut(|world| match world.get_resource_mut::<NavDebugConfig>() {
        Some(config) => {
            config.flags = NavDebugFlags::from_bits_truncate(flags);
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_flags` must point to a writable `u32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_get_flags(out_flags: *mut u32) -> StatusCode {
    if out_flags.is_null() {
        set_last_error("out_flags must not be null");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| match world.get_resource::<NavDebugConfig>() {
        Some(config) => {
            unsafe { *out_flags = config.flags.bits() };
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[no_mangle]
pub extern "C" fn acacia_nav_debug_set_overlay_alpha(alpha: f32) -> StatusCode {
    if !alpha.is_finite() {
        set_last_error("overlay alpha must be finite");
        return StatusCode::InternalError;
    }
    match with_world_mut(|world| match world.get_resource_mut::<NavDebugConfig>() {
        Some(config) => {
            config.overlay_alpha = alpha.clamp(0.0, 1.0);
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_alpha` must point to a writable `f32`.
#[no_mangle]
pub unsafe extern "C" fn acacia_nav_debug_get_overlay_alpha(out_alpha: *mut f32) -> StatusCode {
    if out_alpha.is_null() {
        set_last_error("out_alpha must not be null");
        return StatusCode::InvalidArgument;
    }
    match with_world(|world| match world.get_resource::<NavDebugConfig>() {
        Some(config) => {
            unsafe { *out_alpha = config.overlay_alpha };
            StatusCode::Ok
        }
        None => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
    }) {
        Some(status) => status,
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
