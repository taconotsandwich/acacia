use acacia_scripting_core::abi::{ArgError, Out, copy_exact, out_slice, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode, report};

use super::common::{checked_tile_id, loaded_tileset, with_tilemap};

/// The property key an export read from `key_ptr` with `abi::utf8`, or
/// `InvalidArgument` when that read failed or the key is empty: an empty key
/// names no property.
pub(crate) fn property_key(key: Result<&str, ArgError>) -> Result<&str, StatusCode> {
    let key = key.map_err(|err| report("key_ptr", err))?;
    if key.is_empty() {
        set_last_error("property key cannot be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(key)
}

/// Look up one tile property. `extract` enforces the exact TOML value type
/// and writes the typed output, returning whether it matched. A missing key
/// or a type mismatch reports `out_found = 0` and still returns `Ok`.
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
        let id = match checked_tile_id(&tileset, tile_id) {
            Ok(id) => id,
            Err(status) => return status,
        };
        let value = tileset.tiles[id as usize].properties.get(key);
        let found = value.map(extract).unwrap_or(false);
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
pub unsafe extern "C" fn acacia_tilemap_tile_property_bool(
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
        match value.as_bool() {
            Some(v) => {
                out_value.write(u8::from(v));
                true
            }
            None => false,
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
pub unsafe extern "C" fn acacia_tilemap_tile_property_i64(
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
        match value.as_integer() {
            Some(v) => {
                out_value.write(v);
                true
            }
            None => false,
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
pub unsafe extern "C" fn acacia_tilemap_tile_property_f64(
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
        match value.as_float() {
            Some(v) => {
                out_value.write(v);
                true
            }
            None => false,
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
pub unsafe extern "C" fn acacia_tilemap_tile_property_string(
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
        match value.as_str() {
            Some(s) => {
                let bytes = s.as_bytes();
                out_len.write(bytes.len() as i32);
                let _ = copy_exact(out_buf, bytes);
                true
            }
            None => false,
        }
    })
}
