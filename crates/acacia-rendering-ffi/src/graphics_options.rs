//! `acacia_graphics_*` option exports over `acacia-render`'s [`Graphics`].
//! A render scale or sample count of zero crosses the ABI as `None`: the
//! value the render pipeline settings choose. Each option reaches only
//! part of the output; [`Graphics`] says which part.

use acacia_ffi_abi::{ArgError, Out};
use acacia_render::{Graphics, MsaaSampleCount, engine};
use acacia_scripting_core::checked_write::{read_resource, write_resource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

const GRAPHICS_OVERLAY: &str = "graphics";
const MISSING_GRAPHICS: &str = "graphics options resource is unavailable";

fn read_graphics<T>(out: Out<'_, T>, value: impl FnOnce(&Graphics) -> T) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match read_resource::<Graphics>(GRAPHICS_OVERLAY, MISSING_GRAPHICS) {
        Ok(graphics) => {
            out.write(value(&graphics));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Read the render scale the cameras draw at into `out`, or 0 when the
/// render pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_render_scale(out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_graphics(out, |graphics| graphics.render_scale().unwrap_or(0.0)))
}

/// Draw the cameras at `render_scale` times their outputs' size, or at the
/// scale the render pipeline settings choose for 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_render_scale(render_scale: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let render_scale = (render_scale != 0.0).then_some(render_scale);
        write_resource(
            GRAPHICS_OVERLAY,
            MISSING_GRAPHICS,
            |graphics| engine::check_set_render_scale(graphics, render_scale),
            engine::apply_set_render_scale,
        )
    })
}

/// Read the multisample count the cameras draw with into `out`, or 0 when
/// the render pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_msaa_sample_count(out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_graphics(out, |graphics| {
            graphics.msaa_sample_count().map_or(0, |count| count as u32)
        })
    })
}

/// Draw the cameras with `msaa_sample_count` samples a pixel (1, 2, 4 or
/// 8), or with the count the render pipeline settings choose for 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_msaa_sample_count(msaa_sample_count: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let msaa_sample_count = match msaa_sample_count {
            0 => None,
            1 => Some(MsaaSampleCount::One),
            2 => Some(MsaaSampleCount::Two),
            4 => Some(MsaaSampleCount::Four),
            8 => Some(MsaaSampleCount::Eight),
            _ => {
                set_last_error("msaa_sample_count must be 1, 2, 4 or 8, or 0 for the render pipeline's count");
                return StatusCode::InvalidArgument;
            }
        };
        write_resource::<Graphics, _, core::convert::Infallible>(
            GRAPHICS_OVERLAY,
            MISSING_GRAPHICS,
            |_| Ok(msaa_sample_count),
            engine::apply_set_msaa_sample_count,
        )
    })
}

/// Read the brightness the composite shows what it draws at into `out`.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_get_brightness(out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_graphics(out, Graphics::brightness))
}

/// Show what the composite draws at `brightness`: 1 shows it as drawn.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_graphics_set_brightness(brightness: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_resource(
            GRAPHICS_OVERLAY,
            MISSING_GRAPHICS,
            |graphics| engine::check_set_brightness(graphics, brightness),
            engine::apply_set_brightness,
        )
    })
}

#[cfg(test)]
#[path = "tests/graphics_options.rs"]
mod tests;
