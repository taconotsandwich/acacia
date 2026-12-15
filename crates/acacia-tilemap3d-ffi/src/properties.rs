//! Collision and property queries off the tilemap's loaded `Tileset3D`.

use acacia_scripting_core::abi::{ArgError, Out};
use acacia_scripting_core::ffi::binary_codec::{
    read_bool_property, read_f64_property, read_i64_property, read_string_property,
};
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::tilemap3d::{TileCollision3D, TileDef3D};
use glam::IVec3;

use crate::common::{checked_tile, loaded_tileset, observed_tile, with_tilemap};

fn has_collision(tile: &TileDef3D) -> bool {
    !matches!(tile.collision, TileCollision3D::None)
}

/// Whether the cell holds a tile whose tileset definition carries a
/// collision shape. Sees the calling script's pending writes during
/// deferred dispatch.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_cell_has_collision(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_has_collision: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_has_collision.is_null() {
            return report("out_has_collision", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, e, tilemap| {
            let tileset = match loaded_tileset(world, tilemap) {
                Ok(tileset) => tileset,
                Err(status) => return status,
            };
            let has = observed_tile(e, tilemap, IVec3::new(x, y, z))
                .tile_id()
                .and_then(|id| tileset.tile(id))
                .is_some_and(has_collision);
            out_has_collision.write(u8::from(has));
            StatusCode::Ok
        })
    })
}

/// Whether a tileset tile definition carries a collision shape.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_has_collision(
    entity: FfiEntity,
    tile_id: i32,
    out_has_collision: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        if out_has_collision.is_null() {
            return report("out_has_collision", ArgError::Null { len: None });
        }
        with_tilemap(entity, |world, _, tilemap| {
            let has = match loaded_tileset(world, tilemap)
                .and_then(|tileset| checked_tile(&tileset, tile_id).map(has_collision))
            {
                Ok(has) => has,
                Err(status) => return status,
            };
            out_has_collision.write(u8::from(has));
            StatusCode::Ok
        })
    })
}

fn lookup_tile_property(
    entity: FfiEntity,
    tile_id: i32,
    key: &str,
    extract: &mut dyn FnMut(&acacia_binary::Value) -> bool,
) -> Result<(), StatusCode> {
    let status = with_tilemap(entity, |world, _, tilemap| {
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let tile = match checked_tile(&tileset, tile_id) {
            Ok(tile) => tile,
            Err(status) => return status,
        };
        if let Some(value) = tile.properties.get(key) {
            let _ = extract(value);
        }
        StatusCode::Ok
    });
    if status == StatusCode::Ok { Ok(()) } else { Err(status) }
}

/// Look up a boolean tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; it may be null only
/// when `key_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_bool(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, u8>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller ensures `key_ptr` addresses `key_len` readable bytes.
        unsafe {
            read_bool_property(key_ptr, key_len, out_value, out_found, |key, extract| {
                lookup_tile_property(entity, tile_id, key, extract)
            })
        }
    })
}

/// Look up an integer tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; it may be null only
/// when `key_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_i64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, i64>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller ensures `key_ptr` addresses `key_len` readable bytes.
        unsafe {
            read_i64_property(key_ptr, key_len, out_value, out_found, |key, extract| {
                lookup_tile_property(entity, tile_id, key, extract)
            })
        }
    })
}

/// Look up a float tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; it may be null only
/// when `key_len` is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_f64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, f64>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller ensures `key_ptr` addresses `key_len` readable bytes.
        unsafe {
            read_f64_property(key_ptr, key_len, out_value, out_found, |key, extract| {
                lookup_tile_property(entity, tile_id, key, extract)
            })
        }
    })
}

/// Look up a string tile property. `out_len` always receives the value's
/// UTF-8 byte length; the bytes are copied into `out_buf` only when `buf_len`
/// is large enough, so callers probe with `buf_len = 0` and retry.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes and `out_buf` to at
/// least `buf_len` writable bytes; either may be null only when its length
/// is 0.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_string(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_scripting_core::abi::guard(|| {
        // SAFETY: caller ensures `key_ptr` and `out_buf` hold `key_len` / `buf_len` bytes.
        unsafe {
            read_string_property(
                key_ptr,
                key_len,
                out_buf,
                buf_len,
                out_len,
                out_found,
                |key, extract| lookup_tile_property(entity, tile_id, key, extract),
            )
        }
    })
}
