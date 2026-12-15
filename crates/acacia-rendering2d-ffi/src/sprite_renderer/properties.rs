use crate::overlays::{
    overlay_record_sprite_renderer_flip_x, overlay_record_sprite_renderer_flip_y, overlay_record_sprite_renderer_order,
    overlay_record_sprite_renderer_visible,
};
use acacia_render2d::{FLAG_FLIP_X, FLAG_FLIP_Y, FLAG_VISIBLE};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

use super::{FFI_ERROR_BOOL, FFI_ERROR_I32, bool_from_ffi, read_sprite_renderer, update_sprite_renderer};

/// Change horizontal UV orientation without moving the sprite's world anchor.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_flip_x(entity: FfiEntity, flip: FfiBool) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let flip = match bool_from_ffi(flip, "flip_x") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_flip_x(e, flip),
            move |renderer| renderer.flags.set(FLAG_FLIP_X, flip),
        )
    })
}

/// Return horizontal flip, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_flip_x(entity: FfiEntity) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| FfiBool::from(renderer.flip_x()))
            .unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Change vertical UV orientation without moving the sprite's world anchor.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_flip_y(entity: FfiEntity, flip: FfiBool) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let flip = match bool_from_ffi(flip, "flip_y") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_flip_y(e, flip),
            move |renderer| renderer.flags.set(FLAG_FLIP_Y, flip),
        )
    })
}

/// Return vertical flip, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_flip_y(entity: FfiEntity) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| FfiBool::from(renderer.flip_y()))
            .unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Control sprite emission without disabling the entity or its other components.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_visible(entity: FfiEntity, visible: FfiBool) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let visible = match bool_from_ffi(visible, "visible") {
            Ok(value) => value,
            Err(status) => return status,
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_visible(e, visible),
            move |renderer| renderer.flags.set(FLAG_VISIBLE, visible),
        )
    })
}

/// Return visibility, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_visible(entity: FfiEntity) -> FfiBool {
    acacia_scripting_core::abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| FfiBool::from(renderer.is_visible()))
            .unwrap_or(FFI_ERROR_BOOL)
    })
}

/// Set sorting order within the sprite's layer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_set_sorting_order(entity: FfiEntity, order: i32) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        let Ok(order) = i16::try_from(order) else {
            set_last_error("sorting order must fit in i16");
            return StatusCode::InvalidArgument;
        };
        update_sprite_renderer(
            entity,
            |e| overlay_record_sprite_renderer_order(e, order),
            move |renderer| renderer.order_in_layer = order,
        )
    })
}

/// Return sorting order, or the error sentinel for an absent/dead renderer.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_sprite_renderer_get_sorting_order(entity: FfiEntity) -> i32 {
    acacia_scripting_core::abi::guard(|| {
        read_sprite_renderer(entity)
            .map(|renderer| i32::from(renderer.order_in_layer))
            .unwrap_or(FFI_ERROR_I32)
    })
}
