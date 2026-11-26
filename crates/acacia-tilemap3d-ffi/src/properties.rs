//! Collision and property queries off the tilemap's loaded `Tileset3D`.

use acacia_scripting_core::abi::{ArgError, Out, copy_exact, out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};
use acacia_tilemap::tilemap3d::{TileCollision3D, TileDef3D};
use glam::IVec3;

use crate::common::{checked_tile, loaded_tileset, observed_tile, with_tilemap};

/// The property key an export read from `key_ptr` with `abi::utf8`, or
/// `InvalidArgument` when that read failed or the key is empty: an empty key
/// names no property.
fn property_key(key: Result<&str, ArgError>) -> Result<&str, StatusCode> {
    let key = key.map_err(|err| report("key_ptr", err))?;
    if key.is_empty() {
        set_last_error("property key cannot be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(key)
}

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
}

/// Whether a tileset tile definition carries a collision shape.
#[cfg_attr(all(windows, target_env = "msvc"), acacia_ffi_abi::native_export)]
#[unsafe(no_mangle)]
pub extern "C" fn acacia_tilemap3d_tile_has_collision(
    entity: FfiEntity,
    tile_id: i32,
    out_has_collision: Out<'_, u8>,
) -> StatusCode {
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
}

/// Look up one tile property. `extract` enforces the exact value type and
/// writes the typed output, returning whether it matched. A missing key or
/// a type mismatch reports `out_found = 0` and still returns `Ok`.
fn tile_property(
    entity: FfiEntity,
    tile_id: i32,
    key: &str,
    out_found: Out<'_, u8>,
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
        let found = tile.properties.get(key).is_some_and(extract);
        out_found.write(u8::from(found));
        StatusCode::Ok
    })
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
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `key_ptr` as `key_len` readable bytes, or null with a
    // zero length.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        value
            .as_bool()
            .inspect(|&v| {
                out_value.write(u8::from(v));
            })
            .is_some()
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
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `key_ptr` as `key_len` readable bytes, or null with a
    // zero length.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        value
            .as_integer()
            .inspect(|&v| {
                out_value.write(v);
            })
            .is_some()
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
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `key_ptr` as `key_len` readable bytes, or null with a
    // zero length.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    tile_property(entity, tile_id, key, out_found, |value| {
        value
            .as_float()
            .inspect(|&v| {
                out_value.write(v);
            })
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
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: C# passes `out_buf` as `buf_len` writable bytes, or null with a
    // zero length.
    let out_buf = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
    // SAFETY: C# passes `key_ptr` as `key_len` readable bytes, or null with a
    // zero length.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    let mut out_len = out_len;
    out_len.reborrow().write(0);
    tile_property(entity, tile_id, key, out_found, |value| {
        let Some(bytes) = value.as_str().map(str::as_bytes) else {
            return false;
        };
        let Ok(len) = i32::try_from(bytes.len()) else {
            return false;
        };
        out_len.write(len);
        let _ = copy_exact(out_buf, bytes);
        true
    })
}
