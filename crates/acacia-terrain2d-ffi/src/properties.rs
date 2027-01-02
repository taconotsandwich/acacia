use acacia_app::{SortLayer, SortOrder};
use acacia_core::{AssetId, Color};
use acacia_ffi_abi::{IdIn, IdOut, In, Out, required};
use acacia_loader::Handle;
use acacia_scripting_core::{StatusCode, report, types::FfiEntity};
use acacia_terrain2d::TerrainError;
use acacia_terrain2d::engine::Terrain2DProfileHandle;

use crate::access::{get_property, mutate};
use crate::types::invalid;

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_spline_detail(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.spline_detail() as i32))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_spline_detail(entity: FfiEntity, value: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(entity, move |terrain| {
            terrain.set_spline_detail(u32::try_from(value).map_err(|_| TerrainError::Detail)?)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_corner_angle_threshold(
    entity: FfiEntity,
    out_value: Out<'_, f32>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.corner_angle_threshold()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_corner_angle_threshold(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| mutate(entity, move |terrain| terrain.set_corner_angle_threshold(value)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_fill_pixels_per_unit(entity: FfiEntity, out_value: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.fill_pixels_per_unit()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_fill_pixels_per_unit(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| mutate(entity, move |terrain| terrain.set_fill_pixels_per_unit(value)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_world_space_uv(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| u8::from(terrain.world_space_uv())))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_world_space_uv(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if value > 1 {
            return invalid("shape flag must be zero or one");
        }
        mutate(entity, move |terrain| {
            terrain.set_world_space_uv(value != 0);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_stretch_uv(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| u8::from(terrain.stretch_uv())))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_stretch_uv(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if value > 1 {
            return invalid("shape flag must be zero or one");
        }
        mutate(entity, move |terrain| {
            terrain.set_stretch_uv(value != 0);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_sort_layer(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.sort_layer().index()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_sort_layer(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(entity, move |terrain| {
            terrain.set_sort_layer(SortLayer::new(value));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_sort_order(entity: FfiEntity, out_value: Out<'_, i16>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.sort_order().value()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_sort_order(entity: FfiEntity, value: i16) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(entity, move |terrain| {
            terrain.set_sort_order(SortOrder::new(value));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_update_collider(entity: FfiEntity, out_value: Out<'_, u8>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| u8::from(terrain.update_collider())))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_update_collider(entity: FfiEntity, value: u8) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        if value > 1 {
            return invalid("shape flag must be zero or one");
        }
        mutate(entity, move |terrain| {
            terrain.set_update_collider(value != 0);
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_collider_detail(entity: FfiEntity, out_value: Out<'_, i32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.collider_detail() as i32))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_collider_detail(entity: FfiEntity, value: i32) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        mutate(entity, move |terrain| {
            terrain.set_collider_detail(u32::try_from(value).map_err(|_| TerrainError::Detail)?)
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_collider_offset(entity: FfiEntity, out_value: Out<'_, f32>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.collider_offset()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_collider_offset(entity: FfiEntity, value: f32) -> StatusCode {
    acacia_ffi_abi::guard(|| mutate(entity, move |terrain| terrain.set_collider_offset(value)))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_profile(entity: FfiEntity, out_value: IdOut<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| *terrain.profile().id().value().as_bytes()))
}

/// A nil UUID removes the profile.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_profile(entity: FfiEntity, value: IdIn<'_>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let bytes = match required(value) {
            Ok(bytes) => *bytes,
            Err(err) => return report("value", err),
        };
        let id = AssetId::from_uuid(uuid::Uuid::from_bytes(bytes));
        mutate(entity, move |terrain| {
            terrain.set_profile_handle(Handle::new(id));
            Ok(())
        })
    })
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_get_color(entity: FfiEntity, out_value: Out<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| get_property(entity, out_value, |terrain| terrain.color()))
}

#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_terrain2d_set_color(entity: FfiEntity, value: In<'_, Color>) -> StatusCode {
    acacia_ffi_abi::guard(|| {
        let color = match required(value) {
            Ok(value) => *value,
            Err(err) => return report("value", err),
        };
        let Some(color) = acacia_core::engine::checked_color(&color) else {
            return invalid("value must have channels in 0..=1");
        };
        mutate(entity, move |terrain| terrain.set_color(color))
    })
}
