use acacia_navigation_core::{NavDebugConfig, NavDebugFlags};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::StatusCode;

#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_set_enabled(enabled: u8) -> StatusCode {
    match write_resource_optional::<NavDebugConfig, _>(|config| {
        config.enabled = enabled != 0;
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_set_flags(flags: u32) -> StatusCode {
    match write_resource_optional::<NavDebugConfig, _>(|config| {
        config.flags = NavDebugFlags::from_bits_truncate(flags);
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_flags` must point to a writable `u32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_debug_get_flags(out_flags: *mut u32) -> StatusCode {
    if out_flags.is_null() {
        set_last_error("out_flags must not be null");
        return StatusCode::InvalidArgument;
    }
    match read_resource_optional::<NavDebugConfig, _>(|config| {
        unsafe { *out_flags = config.flags.bits() };
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_set_overlay_alpha(alpha: f32) -> StatusCode {
    if !alpha.is_finite() {
        set_last_error("overlay alpha must be finite");
        return StatusCode::InternalError;
    }
    match write_resource_optional::<NavDebugConfig, _>(|config| {
        config.overlay_alpha = alpha.clamp(0.0, 1.0);
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}

/// # Safety
///
/// `out_alpha` must point to a writable `f32`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_nav_debug_get_overlay_alpha(out_alpha: *mut f32) -> StatusCode {
    if out_alpha.is_null() {
        set_last_error("out_alpha must not be null");
        return StatusCode::InvalidArgument;
    }
    match read_resource_optional::<NavDebugConfig, _>(|config| {
        unsafe { *out_alpha = config.overlay_alpha };
        StatusCode::Ok
    }) {
        Some(Some(status)) => status,
        Some(None) => {
            set_last_error("NavDebugConfig resource not found");
            StatusCode::InternalError
        }
        None => {
            set_last_error("no world pointer set");
            StatusCode::InternalError
        }
    }
}
