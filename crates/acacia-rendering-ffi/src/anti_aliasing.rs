//! `acacia_anti_aliasing_*` option exports over `acacia-post`'s
//! [`AntiAliasing`]. The mode crosses the ABI as None 0 or Fxaa 1, and -1
//! for each renderer's mode.

use acacia_ffi_abi::{ArgError, Out};
use acacia_post::{AntiAliasing, AntiAliasingMode, engine};
use acacia_scripting_core::checked_write::{read_resource_with, write_resource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

const ANTI_ALIASING_OVERLAY: &str = "anti_aliasing";
const MISSING_ANTI_ALIASING: &str = "anti-aliasing option resource is unavailable";

/// Read the anti-aliasing mode into `out` (None 0, Fxaa 1), or -1 when each
/// renderer's mode applies.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_anti_aliasing_get_mode(out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out.is_null() {
            return report("out", ArgError::Null { len: None });
        }
        read_resource_with(
            ANTI_ALIASING_OVERLAY,
            MISSING_ANTI_ALIASING,
            |options: &AntiAliasing| {
                out.write(match options.mode() {
                    None => -1,
                    Some(AntiAliasingMode::Fxaa) => 1,
                    Some(_) => 0,
                });
                StatusCode::Ok
            },
        )
        .unwrap_or_else(|status| status)
    })
}

/// Smooth edges with `mode` (None 0, Fxaa 1), or with each renderer's mode
/// for -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_anti_aliasing_set_mode(mode: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mode = match mode {
            -1 => None,
            0 => Some(AntiAliasingMode::None),
            1 => Some(AntiAliasingMode::Fxaa),
            _ => {
                set_last_error("mode must be 0 or 1, or -1 for each renderer's");
                return StatusCode::InvalidArgument;
            }
        };
        write_resource::<AntiAliasing, _, core::convert::Infallible>(
            ANTI_ALIASING_OVERLAY,
            MISSING_ANTI_ALIASING,
            |_| Ok(mode),
            engine::apply_set_anti_aliasing_mode,
        )
    })
}

#[cfg(test)]
#[path = "tests/anti_aliasing.rs"]
mod tests;
