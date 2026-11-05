use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::{
    overlay_record_sprite_renderer_color, overlay_record_sprite_renderer_fill,
};
use acacia_scripting_core::types::FfiColor;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{read_sprite_renderer, update_sprite_renderer};

/// Read an sRGB colour argument whose channels must be finite and in `0..=1`.
unsafe fn rgba_from_ptr(color: *const FfiColor, name: &str) -> Result<[f32; 4], StatusCode> {
    let Some(color) = (unsafe { color.as_ref() }) else {
        set_last_error(&format!("null sprite {name} pointer"));
        return Err(StatusCode::InvalidArgument);
    };
    let rgba = [color.r, color.g, color.b, color.a];
    if !rgba
        .iter()
        .all(|channel| channel.is_finite() && (0.0..=1.0).contains(channel))
    {
        set_last_error(&format!(
            "sprite {name} channels must be finite and in range 0..1"
        ));
        return Err(StatusCode::InvalidArgument);
    }
    Ok(rgba)
}

/// Set a sprite's sRGB tint and alpha multiplier.
///
/// # Safety
/// `color` must point to one readable `FfiColor`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_set_color(
    entity: FfiEntity,
    color: *const FfiColor,
) -> StatusCode {
    let rgba = match unsafe { rgba_from_ptr(color, "color") } {
        Ok(rgba) => rgba,
        Err(status) => return status,
    };
    update_sprite_renderer(
        entity,
        |e| overlay_record_sprite_renderer_color(e, rgba),
        move |renderer| renderer.color = rgba,
    )
}

/// Read a sprite's sRGB tint and alpha multiplier, including this script's pending write.
///
/// # Safety
/// `out_color` must point to one writable `FfiColor`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_get_color(
    entity: FfiEntity,
    out_color: *mut FfiColor,
) -> StatusCode {
    if out_color.is_null() {
        set_last_error("null sprite color output");
        return StatusCode::InvalidArgument;
    }
    let renderer = match read_sprite_renderer(entity) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    let [r, g, b, a] = renderer.color;
    unsafe {
        *out_color = FfiColor { r, g, b, a };
    }
    StatusCode::Ok
}

/// Set a sprite's sRGB fill colour; alpha is the fill amount.
///
/// # Safety
/// `fill` must point to one readable `FfiColor`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_set_fill(
    entity: FfiEntity,
    fill: *const FfiColor,
) -> StatusCode {
    let rgba = match unsafe { rgba_from_ptr(fill, "fill") } {
        Ok(rgba) => rgba,
        Err(status) => return status,
    };
    update_sprite_renderer(
        entity,
        |e| overlay_record_sprite_renderer_fill(e, rgba),
        move |renderer| renderer.fill = rgba,
    )
}

/// Read a sprite's sRGB fill colour and amount, including this script's pending write.
///
/// # Safety
/// `out_fill` must point to one writable `FfiColor`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_get_fill(
    entity: FfiEntity,
    out_fill: *mut FfiColor,
) -> StatusCode {
    if out_fill.is_null() {
        set_last_error("null sprite fill output");
        return StatusCode::InvalidArgument;
    }
    let renderer = match read_sprite_renderer(entity) {
        Ok(renderer) => renderer,
        Err(status) => return status,
    };
    let [r, g, b, a] = renderer.fill;
    unsafe {
        *out_fill = FfiColor { r, g, b, a };
    }
    StatusCode::Ok
}
