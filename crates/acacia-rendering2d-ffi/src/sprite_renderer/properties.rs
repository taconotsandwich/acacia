use crate::overlays::{
    overlay_record_sprite_renderer_flip_x, overlay_record_sprite_renderer_flip_y,
    overlay_record_sprite_renderer_sort_layer, overlay_record_sprite_renderer_sort_order,
    overlay_record_sprite_renderer_visible,
};
use acacia_app::{SortLayer, SortOrder};
use acacia_ffi_abi::{ArgError, Out};
use acacia_scripting_core::error_buffer::report;
use acacia_scripting_core::{FfiBool, FfiEntity, StatusCode};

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
