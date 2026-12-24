//! `acacia_shadows_*` option exports over `acacia-light3d`'s [`Shadows`].
//! An option left to the renderer crosses the ABI as -1 for the quality and
//! filter and as 0 for the atlas size and cascade count.

use acacia_ffi_abi::{ArgError, Out};
use acacia_light3d::Shadows;
use acacia_light3d::engine;
use acacia_light3d::shadow::{ShadowFilter, ShadowQuality};
use acacia_scripting_core::checked_write::{read_resource, write_resource};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

const SHADOWS_OVERLAY: &str = "shadows";
const MISSING_SHADOWS: &str = "shadow options resource is unavailable";

fn read_shadows<T>(out: Out<'_, T>, value: impl FnOnce(&Shadows) -> T) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    match read_resource::<Shadows>(SHADOWS_OVERLAY, MISSING_SHADOWS) {
        Ok(shadows) => {
            out.write(value(&shadows));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

fn write_shadows<V: Clone + Send + Sync + 'static>(value: V, apply: fn(&mut Shadows, V)) -> StatusCode {
    write_resource::<Shadows, V, core::convert::Infallible>(SHADOWS_OVERLAY, MISSING_SHADOWS, |_| Ok(value), apply)
}

fn refuse(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

/// Read the shadow quality into `out` (Low 0 to Ultra 3), or -1 when the
/// renderer's applies.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_get_quality(out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_shadows(out, |shadows| match shadows.quality() {
            None => -1,
            Some(ShadowQuality::Low) => 0,
            Some(ShadowQuality::Medium) => 1,
            Some(ShadowQuality::High) => 2,
            Some(ShadowQuality::Ultra) => 3,
        })
    })
}

/// Draw shadows at `quality` (Low 0 to Ultra 3), or at the renderer's for -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_set_quality(quality: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let quality = match quality {
            -1 => None,
            0 => Some(ShadowQuality::Low),
            1 => Some(ShadowQuality::Medium),
            2 => Some(ShadowQuality::High),
            3 => Some(ShadowQuality::Ultra),
            _ => return refuse("quality must be 0 to 3, or -1 for the renderer's"),
        };
        write_shadows(quality, engine::apply_set_shadows_quality)
    })
}

/// Read the shadow atlas size into `out`, or 0 when the renderer's applies.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_get_atlas_size(out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_shadows(out, |shadows| shadows.atlas_size().unwrap_or(0)))
}

/// Draw shadows into an atlas `atlas_size` texels wide and high, or the
/// renderer's for 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_set_atlas_size(atlas_size: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let atlas_size = (atlas_size != 0).then_some(atlas_size);
        write_resource(
            SHADOWS_OVERLAY,
            MISSING_SHADOWS,
            |shadows| engine::check_set_shadows_atlas_size(shadows, atlas_size),
            engine::apply_set_shadows_atlas_size,
        )
    })
}

/// Read the cascade count into `out`, or 0 when the renderer's applies.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_get_cascade_count(out: Out<'_, u32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_shadows(out, |shadows| shadows.cascade_count().unwrap_or(0)))
}

/// Split the directional shadows into `cascade_count` cascades (1 to 4),
/// or the renderer's for 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_set_cascade_count(cascade_count: u32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let cascade_count = (cascade_count != 0).then_some(cascade_count);
        write_resource(
            SHADOWS_OVERLAY,
            MISSING_SHADOWS,
            |shadows| engine::check_set_shadows_cascade_count(shadows, cascade_count),
            engine::apply_set_shadows_cascade_count,
        )
    })
}

/// Read the shadow filter into `out` (Hard 0, Pcf 1, Pcss 2), or -1 when
/// the renderer's applies.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_get_filter(out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        read_shadows(out, |shadows| match shadows.filter() {
            None => -1,
            Some(ShadowFilter::Hard) => 0,
            Some(ShadowFilter::Pcf) => 1,
            Some(ShadowFilter::Pcss) => 2,
        })
    })
}

/// Filter shadow maps with `filter` (Hard 0, Pcf 1, Pcss 2), or with the
/// renderer's for -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_shadows_set_filter(filter: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let filter = match filter {
            -1 => None,
            0 => Some(ShadowFilter::Hard),
            1 => Some(ShadowFilter::Pcf),
            2 => Some(ShadowFilter::Pcss),
            _ => return refuse("filter must be 0 to 2, or -1 for the renderer's"),
        };
        write_shadows(filter, engine::apply_set_shadows_filter)
    })
}

#[cfg(test)]
#[path = "tests/shadows.rs"]
mod tests;
