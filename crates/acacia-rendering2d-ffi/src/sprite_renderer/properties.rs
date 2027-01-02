use crate::overlays::{
    overlay_record_sprite_renderer_draw_mode, overlay_record_sprite_renderer_filter_mode,
    overlay_record_sprite_renderer_flip_x, overlay_record_sprite_renderer_flip_y,
    overlay_record_sprite_renderer_mask_interaction, overlay_record_sprite_renderer_pivot_mode,
    overlay_record_sprite_renderer_size, overlay_record_sprite_renderer_sort_layer,
    overlay_record_sprite_renderer_sort_order, overlay_record_sprite_renderer_visible,
};
use acacia_app::{SortLayer, SortOrder};
use acacia_core::engine::ToScript;
use acacia_ffi_abi::{ArgError, In, Out, required};
use acacia_render2d::{PivotMode, engine};
use acacia_scripting_core::error_buffer::{report, set_last_error};
use acacia_scripting_core::types::FfiVec2;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};
use glam::Vec2;

use super::state::{
    checked_update_sprite_renderer, clear_last_sprite_renderer_error, last_sprite_renderer_error_ordinal,
};
use super::{FFI_ERROR_BOOL, bool_from_ffi, read_sprite_renderer, update_sprite_renderer};

/// Change horizontal UV orientation without moving the sprite's world anchor.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_flip_x(entity: FfiEntity, flip: FfiBool) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let flip = match bool_from_ffi(flip, "flip_x") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_flip_x(e, flip),
            move |renderer| renderer.set_flip_x(flip),
        )
    })
}

/// Return horizontal flip, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_flip_x(entity: FfiEntity) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| FfiBool::from(renderer.flip_x()))
            .unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Change vertical UV orientation without moving the sprite's world anchor.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_flip_y(entity: FfiEntity, flip: FfiBool) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let flip = match bool_from_ffi(flip, "flip_y") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_flip_y(e, flip),
            move |renderer| renderer.set_flip_y(flip),
        )
    })
}

/// Return vertical flip, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_flip_y(entity: FfiEntity) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| FfiBool::from(renderer.flip_y()))
            .unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Control sprite emission without disabling the entity or its other components.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_visible(entity: FfiEntity, visible: FfiBool) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let visible = match bool_from_ffi(visible, "visible") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_visible(e, visible),
            move |renderer| renderer.set_visible(visible),
        )
    })
}

/// Return visibility, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_visible(entity: FfiEntity) -> FfiBool {
    acacia_ffi_abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| FfiBool::from(renderer.is_visible()))
            .unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Write the value `read` takes from the sprite renderer, including this
/// script's pending write.
fn write_property<T>(
    entity: FfiEntity,
    out: Out<'_, T>,
    name: &'static str,
    read: impl FnOnce(&acacia_render2d::SpriteRenderer) -> T,
) -> StatusCode {
    if out.is_null() {
        return report(name, ArgError::Null { len: None });
    }
    match read_sprite_renderer(entity) {
        Ok(renderer) => {
            out.write(read(&renderer));
            StatusCode::Ok
        }
        Err(status) => status,
    }
}

/// Set the sprite's sort layer, an index into the project's sort layers.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_sort_layer(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let layer = SortLayer::new(value);
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_sort_layer(e, layer),
            move |renderer| renderer.set_sort_layer(layer),
        )
    })
}

/// Read the sprite's sort layer, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_sort_layer(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", |renderer| renderer.sort_layer().index()))
}

/// Set the sprite's sort order within its sort layer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_sort_order(entity: FfiEntity, value: i16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let order = SortOrder::new(value);
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_sort_order(e, order),
            move |renderer| renderer.set_sort_order(order),
        )
    })
}

/// Read the sprite's sort order, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_sort_order(entity: FfiEntity, out_value: Out<'_, i16>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_value, "out_value", |renderer| renderer.sort_order().value()))
}

/// Return the [`acacia_render2d::SpriteRendererError`] ordinal from the most
/// recent failed `SpriteRenderer` write on this thread, or `255` when none.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_last_error() -> u8 {
    acacia_ffi_abi::guard(last_sprite_renderer_error_ordinal)
}

/// Set the sprite's draw mode (`0 = Simple`, `1 = Sliced`, `2 = Tiled`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_draw_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_renderer_error();
        let Some(mode) = engine::sprite_draw_mode_from_u8(mode) else {
            set_last_error("draw_mode must be 0 (Simple), 1 (Sliced), or 2 (Tiled)");
            return StatusCode::InvalidArgument;
        };
        checked_update_sprite_renderer(
            entity,
            |current| engine::check_set_draw_mode(current, mode),
            overlay_record_sprite_renderer_draw_mode,
            engine::apply_set_draw_mode,
        )
    })
}

/// Read the sprite's draw mode, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_draw_mode(entity: FfiEntity, out_mode: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| write_property(entity, out_mode, "out_mode", |renderer| renderer.draw_mode() as u8))
}

/// Validate and set the target world-unit size used in `Sliced` and `Tiled` modes.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_size(entity: FfiEntity, size: In<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_renderer_error();
        let payload = match required(size) {
            Ok(&value) => Vec2::new(value.x, value.y),
            Err(err) => return report("size", err),
        };
        checked_update_sprite_renderer(
            entity,
            |current| engine::check_set_size(current, payload),
            overlay_record_sprite_renderer_size,
            engine::apply_set_size,
        )
    })
}

/// Read the target world-unit size stored on the sprite renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_size(entity: FfiEntity, out_size: Out<'_, FfiVec2>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_property(entity, out_size, "out_size", |renderer| {
            let size = renderer.size();
            FfiVec2 { x: size.x, y: size.y }
        })
    })
}

/// Set the per-renderer sampler filter override (`0 = Nearest`,
/// `1 = Linear`, `255 = the atlas's filter`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_filter_mode(entity: FfiEntity, mode: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        clear_last_sprite_renderer_error();
        let Some(mode) = engine::sprite_filter_mode_from_u8(mode) else {
            set_last_error("filter_mode must be 0 (Nearest), 1 (Linear), or 255 (the atlas's)");
            return StatusCode::InvalidArgument;
        };
        checked_update_sprite_renderer(
            entity,
            |current| engine::check_set_filter_mode(current, mode),
            overlay_record_sprite_renderer_filter_mode,
            engine::apply_set_filter_mode,
        )
    })
}

/// Read the per-renderer sampler filter override, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_filter_mode(entity: FfiEntity, out_mode: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_property(entity, out_mode, "out_mode", |renderer| {
            engine::sprite_filter_mode_to_u8(renderer.filter_mode())
        })
    })
}

/// Set the sprite mask interaction (`0 = None`, `1 = VisibleInsideMask`, `2 = VisibleOutsideMask`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_mask_interaction(entity: FfiEntity, interaction: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let Some(interaction) = engine::sprite_mask_interaction_from_u8(interaction) else {
            set_last_error("mask_interaction must be 0 (None), 1 (VisibleInsideMask), or 2 (VisibleOutsideMask)");
            return StatusCode::InvalidArgument;
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_mask_interaction(e, interaction),
            move |renderer| renderer.set_mask_interaction(interaction),
        )
    })
}

/// Read the sprite mask interaction, including this script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_mask_interaction(
    entity: FfiEntity,
    out_interaction: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        write_property(entity, out_interaction, "out_interaction", |renderer| {
            engine::sprite_mask_interaction_to_u8(renderer.mask_interaction())
        })
    })
}

/// Set the sprite pivot mode (`is_override == 0` uses the asset pivot; `1`
/// overrides with `pivot`).
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_pivot_mode(
    entity: FfiEntity,
    is_override: u8,
    pivot: In<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let mode = match is_override {
            0 => PivotMode::Asset,
            1 => {
                let raw = match required(pivot) {
                    Ok(value) => *value,
                    Err(err) => return report("pivot", err),
                };
                let vec = Vec2::new(raw.x, raw.y);
                if !vec.is_finite() {
                    set_last_error("sprite pivot must be finite");
                    return StatusCode::InvalidArgument;
                }
                PivotMode::Override(vec.to_script())
            }
            _ => {
                set_last_error("pivot_mode is_override must be 0 (Asset) or 1 (Override)");
                return StatusCode::InvalidArgument;
            }
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_pivot_mode(e, mode),
            move |renderer| renderer.set_pivot_mode(mode),
        )
    })
}

/// Read the sprite pivot mode (`0 = Asset`, `1 = Override`), including this
/// script's pending write.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_pivot_mode(
    entity: FfiEntity,
    out_is_override: Out<'_, u8>,
    out_pivot: Out<'_, FfiVec2>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if out_is_override.is_null() {
            return report("out_is_override", ArgError::Null { len: None });
        }
        if out_pivot.is_null() {
            return report("out_pivot", ArgError::Null { len: None });
        }
        match read_sprite_renderer(entity) {
            Ok(renderer) => {
                match renderer.pivot_mode() {
                    PivotMode::Override(pivot) => {
                        out_is_override.write(1);
                        out_pivot.write(FfiVec2 { x: pivot.x, y: pivot.y });
                    }
                    _ => {
                        out_is_override.write(0);
                        out_pivot.write(FfiVec2 { x: 0.0, y: 0.0 });
                    }
                }
                StatusCode::Ok
            }
            Err(status) => status,
        }
    })
}
