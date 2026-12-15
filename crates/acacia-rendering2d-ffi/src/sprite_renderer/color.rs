use crate::overlays::{overlay_record_sprite_renderer_color, overlay_record_sprite_renderer_fill};
use acacia_core::Color;
use acacia_scripting_core::abi::{ArgError, In, Out, required};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{read_sprite_renderer, update_sprite_renderer};

/// Read an sRGB colour argument whose channels must be finite and in `0..=1`.
fn rgba(color: In<'_, Color>, name: &'static str) -> Result<Color, StatusCode> {
    let color = required(color).map_err(|err| report(name, err))?;
    let rgba = [color.r, color.g, color.b, color.a];
    if !rgba
        .iter()
        .all(|channel| channel.is_finite() && (0.0..=1.0).contains(channel))
    {
        set_last_error(&format!("sprite {name} channels must be finite and in range 0..1"));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(*color)
}

/// Write an sRGB colour the sprite renderer `read` picks, including this
/// script's pending write.
fn write_rgba(
    entity: FfiEntity,
    out: Out<'_, Color>,
    name: &'static str,
    read: impl FnOnce(&acacia_render2d::SpriteRenderer) -> Color,
) -> StatusCode {
    if out.is_null() {
        return report(name, ArgError::Null { len: None });
    }
    let color = match read_sprite_renderer(entity) {
        Ok(renderer) => read(&renderer),
        Err(status) => return status,
    };
    out.write(color);
    StatusCode::Ok
}

/// Set a sprite's sRGB tint and alpha multiplier.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_color(entity: FfiEntity, color: In<'_, Color>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let rgba = match rgba(color, "color") {
            Ok(rgba) => rgba,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_color(e, rgba),
            move |renderer| renderer.color = rgba,
        )
    })
}

/// Read a sprite's sRGB tint and alpha multiplier, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_color(entity: FfiEntity, out_color: Out<'_, Color>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| write_rgba(entity, out_color, "out_color", |renderer| renderer.color))
}

/// Set a sprite's sRGB fill colour; alpha is the fill amount.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_fill(entity: FfiEntity, fill: In<'_, Color>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let rgba = match rgba(fill, "fill") {
            Ok(rgba) => rgba,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_fill(e, rgba),
            move |renderer| renderer.fill = rgba,
        )
    })
}

/// Read a sprite's sRGB fill colour and amount, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_fill(entity: FfiEntity, out_fill: Out<'_, Color>) -> StatusCode {
    acacia_scripting_core::abi::guard(|| write_rgba(entity, out_fill, "out_fill", |renderer| renderer.fill))
}
