use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::script_commands::overlay_record_sprite_renderer_color;
use acacia_scripting_core::types::FfiColor;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::{read_sprite_renderer, update_sprite_renderer};

/// Set a sprite's sRGB tint and alpha multiplier.
///
/// # Safety
/// `color` must point to one readable `FfiColor`.
#[no_mangle]
pub unsafe extern "C" fn acacia_render2d_sprite_renderer_set_color(
    entity: FfiEntity,
    color: *const FfiColor,
) -> StatusCode {
    let Some(color) = (unsafe { color.as_ref() }) else {
        set_last_error("null sprite color pointer");
        return StatusCode::InvalidArgument;
    };
    let rgba = [color.r, color.g, color.b, color.a];
    if !rgba
        .iter()
        .all(|channel| channel.is_finite() && (0.0..=1.0).contains(channel))
    {
        set_last_error("sprite color channels must be finite and in range 0..1");
        return StatusCode::InvalidArgument;
    }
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
#[no_mangle]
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
