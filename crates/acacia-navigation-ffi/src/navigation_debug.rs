//! FFI bridge for the navigation debug controls. Mirrors
//! `crates/acacia-bindgen/api/navigation_debug.toml`. Used by the
//! (future) editor host to drive the navigation overlay.

use acacia_navigation::debug::{NavDebugConfig, NavDebugFlags};
use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::ffi::access::{read_resource_optional, write_resource_optional};
use acacia_scripting_core::{StatusCode, report};

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_set_enabled(enabled: u8) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_set_flags(flags: u32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_get_flags(out_flags: Out<'_, u32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_flags.is_null() {
            return report("out_flags", ArgError::Null { len: None });
        }
        match read_resource_optional::<NavDebugConfig, _>(|config| {
            out_flags.write(config.flags.bits());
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_set_overlay_alpha(alpha: f32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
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
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_nav_debug_get_overlay_alpha(out_alpha: Out<'_, f32>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_alpha.is_null() {
            return report("out_alpha", ArgError::Null { len: None });
        }
        match read_resource_optional::<NavDebugConfig, _>(|config| {
            out_alpha.write(config.overlay_alpha);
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
    })
}
