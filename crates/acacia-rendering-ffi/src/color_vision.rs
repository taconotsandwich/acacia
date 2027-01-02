//! `acacia_color_vision_*` option exports over `acacia-render`'s
//! [`ColorVision`], the color vision filter a game's options menu sets over
//! the one the render pipeline settings author. A script reads and writes it
//! through the deferred overlay, so a write is seen by the reads after it in
//! the same dispatch and reaches the world when the dispatch commits.
//!
//! Deficiencies and modes cross as their index in `ColorVisionDeficiency::ALL`
//! and `ColorVisionMode::ALL`, the values of the C# enums. Each option crosses
//! as -1 for the one the render pipeline settings author.

use acacia_ffi_abi::{ArgError, Out};
use acacia_render::{ColorVision, ColorVisionDeficiency, ColorVisionMode, engine};
use acacia_scripting_core::checked_write::{read_resource_with, write_resource};
use acacia_scripting_core::{StatusCode, report};

use crate::rendering_error::{keep, rendering_call};

const COLOR_VISION_OVERLAY: &str = "color_vision";
const MISSING_COLOR_VISION: &str = "color vision option resource is unavailable";

/// What crosses the ABI for an option the render pipeline settings author.
const AUTHORED: i32 = -1;

fn read_color_vision<T>(out: Out<'_, T>, value: impl FnOnce(&ColorVision) -> T) -> StatusCode {
    if out.is_null() {
        return report("out", ArgError::Null { len: None });
    }
    read_resource_with(COLOR_VISION_OVERLAY, MISSING_COLOR_VISION, |vision: &ColorVision| {
        out.write(value(vision));
        StatusCode::Ok
    })
    .unwrap_or_else(|status| status)
}

fn index_of<T: Copy + Eq>(value: Option<T>, all: &[T]) -> i32 {
    value
        .and_then(|value| all.iter().position(|candidate| *candidate == value))
        .and_then(|index| i32::try_from(index).ok())
        .unwrap_or(AUTHORED)
}

/// The option `raw` names, or `None` for [`AUTHORED`].
fn from_index<T: Copy>(raw: i32, all: &[T], what: &str) -> Result<Option<T>, String> {
    if raw == AUTHORED {
        return Ok(None);
    }
    usize::try_from(raw)
        .ok()
        .and_then(|index| all.get(index).copied())
        .map(Some)
        .ok_or_else(|| {
            format!(
                "{what} must be from 0 to {}, or -1 for the render pipeline's, found {raw}",
                all.len() - 1
            )
        })
}

/// Read the deficiency the filter simulates or corrects for into `out`
/// (Protanopia 0, Deuteranopia 1, Tritanopia 2), or -1 when the render
/// pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_color_vision_get_deficiency(out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_color_vision(out, |vision| index_of(vision.deficiency(), ColorVisionDeficiency::ALL)))
}

/// Simulate or correct for `deficiency` (Protanopia 0, Deuteranopia 1,
/// Tritanopia 2), or for the one the render pipeline settings choose for -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_color_vision_set_deficiency(deficiency: i32) -> StatusCode {
    rendering_call(|| {
        write_resource(
            COLOR_VISION_OVERLAY,
            MISSING_COLOR_VISION,
            |_: &ColorVision| from_index(deficiency, ColorVisionDeficiency::ALL, "deficiency"),
            engine::apply_set_color_vision_deficiency,
        )
    })
}

/// Read what the filter does to each frame into `out` (Off 0, Simulate 1,
/// Correct 2), or -1 when the render pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_color_vision_get_mode(out: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_color_vision(out, |vision| index_of(vision.mode(), ColorVisionMode::ALL)))
}

/// Draw each frame a player sees through the filter in `mode` (Off 0,
/// Simulate 1, Correct 2), or in the one the render pipeline settings
/// choose for -1.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_color_vision_set_mode(mode: i32) -> StatusCode {
    rendering_call(|| {
        write_resource(
            COLOR_VISION_OVERLAY,
            MISSING_COLOR_VISION,
            |_: &ColorVision| from_index(mode, ColorVisionMode::ALL, "mode"),
            engine::apply_set_color_vision_mode,
        )
    })
}

/// Read how strong the deficiency is into `out`, from 0 to 1, or -1 when
/// the render pipeline settings choose it.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_color_vision_get_strength(out: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| read_color_vision(out, |vision| vision.strength().unwrap_or(AUTHORED as f32)))
}

/// Make the deficiency `strength` strong, from 0 to 1, or as strong as the
/// render pipeline settings choose for -1. Refuses any other strength.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_color_vision_set_strength(strength: f32) -> StatusCode {
    rendering_call(|| {
        let strength = (strength != AUTHORED as f32).then_some(strength);
        write_resource(
            COLOR_VISION_OVERLAY,
            MISSING_COLOR_VISION,
            |vision| engine::check_set_color_vision_strength(vision, strength).inspect_err(keep),
            engine::apply_set_color_vision_strength,
        )
    })
}

#[cfg(test)]
#[path = "tests/color_vision.rs"]
mod tests;
