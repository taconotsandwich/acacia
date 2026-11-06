//! Collision and property queries off the tilemap's loaded `Tileset3D`.

use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};
use glam::IVec3;

use crate::ffi::property_key;
use crate::tilemap3d::{TileCollision3D, TileDef3D};

use super::common::{checked_tile, loaded_tileset, observed_tile, with_tilemap};

fn has_collision(tile: &TileDef3D) -> bool {
    !matches!(tile.collision, TileCollision3D::None)
}

/// Whether the cell holds a tile whose tileset definition carries a
/// collision shape. Sees the calling script's pending writes during
/// deferred dispatch.
///
/// # Safety
///
/// `out_has_collision` must be a valid, writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_cell_has_collision(
    entity: FfiEntity,
    x: i32,
    y: i32,
    z: i32,
    out_has_collision: *mut u8,
) -> StatusCode {
    if out_has_collision.is_null() {
        set_last_error("null collision output pointer");
        return StatusCode::InvalidArgument;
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
        unsafe { *out_has_collision = u8::from(has) };
        StatusCode::Ok
    })
}

/// Whether a tileset tile definition carries a collision shape.
///
/// # Safety
///
/// `out_has_collision` must be a valid, writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_has_collision(
    entity: FfiEntity,
    tile_id: i32,
    out_has_collision: *mut u8,
) -> StatusCode {
    if out_has_collision.is_null() {
        set_last_error("null collision output pointer");
        return StatusCode::InvalidArgument;
    }
    with_tilemap(entity, |world, _, tilemap| {
        let has = match loaded_tileset(world, tilemap)
            .and_then(|tileset| checked_tile(&tileset, tile_id).map(has_collision))
        {
            Ok(has) => has,
            Err(status) => return status,
        };
        unsafe { *out_has_collision = u8::from(has) };
        StatusCode::Ok
    })
}

/// Look up one tile property. `extract` enforces the exact value type and
/// writes the typed output, returning whether it matched. A missing key or
/// a type mismatch reports `out_found = 0` and still returns `Ok`.
fn tile_property(
    entity: FfiEntity,
    tile_id: i32,
    key: String,
    out_found: *mut u8,
    extract: impl FnOnce(&acacia_binary::Value) -> bool,
) -> StatusCode {
    with_tilemap(entity, |world, _, tilemap| {
        let tileset = match loaded_tileset(world, tilemap) {
            Ok(tileset) => tileset,
            Err(status) => return status,
        };
        let tile = match checked_tile(&tileset, tile_id) {
            Ok(tile) => tile,
            Err(status) => return status,
        };
        let found = tile.properties.get(&key).is_some_and(extract);
        unsafe { *out_found = u8::from(found) };
        StatusCode::Ok
    })
}

/// Look up a boolean tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_value` and
/// `out_found` must be valid, writable `u8` pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_bool(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: *mut u8,
    out_found: *mut u8,
) -> StatusCode {
    if out_value.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        value
            .as_bool()
            .inspect(|&v| unsafe { *out_value = u8::from(v) })
            .is_some()
    })
}

/// Look up an integer tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_value` must be a
/// valid, writable `i64` pointer and `out_found` a writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_i64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: *mut i64,
    out_found: *mut u8,
) -> StatusCode {
    if out_value.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        value
            .as_integer()
            .inspect(|&v| unsafe { *out_value = v })
            .is_some()
    })
}

/// Look up a float tile property.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_value` must be a
/// valid, writable `f64` pointer and `out_found` a writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_f64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: *mut f64,
    out_found: *mut u8,
) -> StatusCode {
    if out_value.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        value
            .as_float()
            .inspect(|&v| unsafe { *out_value = v })
            .is_some()
    })
}

/// Look up a string tile property. `out_len` always receives the value's
/// UTF-8 byte length; the bytes are copied into `out_buf` only when
/// `buf_len` is large enough, so callers probe with `buf_len = 0` and
/// retry.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes; `out_buf` must point
/// to at least `buf_len` writable bytes (it may be null only when `buf_len`
/// is 0); `out_len` and `out_found` must be valid, writable pointers.
#[unsafe(no_mangle)]
#[allow(clippy::too_many_arguments)]
pub unsafe extern "C" fn acacia_tilemap3d_tile_property_string(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: *mut i32,
    out_found: *mut u8,
) -> StatusCode {
    if out_len.is_null() || out_found.is_null() {
        set_last_error("null property output pointer");
        return StatusCode::InvalidArgument;
    }
    if buf_len < 0 || (out_buf.is_null() && buf_len != 0) {
        set_last_error("invalid property output buffer");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    unsafe { *out_len = 0 };
    tile_property(entity, tile_id, key, out_found, |value| {
        let Some(bytes) = value.as_str().map(str::as_bytes) else {
            return false;
        };
        let Ok(len) = i32::try_from(bytes.len()) else {
            return false;
        };
        unsafe {
            *out_len = len;
            if buf_len >= len && len > 0 {
                std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
            }
        }
        true
    })
}
