use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{FfiEntity, StatusCode};

use super::common::{checked_tile_id, loaded_tileset, with_tilemap};

/// Decode a UTF-8 property key passed as pointer + length.
///
/// # Safety
///
/// `key_ptr` must point to at least `key_len` readable bytes.
pub(crate) unsafe fn property_key(key_ptr: *const u8, key_len: i32) -> Result<String, StatusCode> {
    if key_ptr.is_null() {
        set_last_error("null property key pointer");
        return Err(StatusCode::InvalidArgument);
    }
    if key_len < 0 {
        set_last_error("negative property key length");
        return Err(StatusCode::InvalidArgument);
    }
    let bytes = unsafe { std::slice::from_raw_parts(key_ptr, key_len as usize) };
    match std::str::from_utf8(bytes) {
        Ok(key) => Ok(key.to_owned()),
        Err(_) => {
            set_last_error("property key is not valid UTF-8");
            Err(StatusCode::InvalidArgument)
        }
    }
}

/// Look up one tile property. `extract` enforces the exact TOML value type
/// and writes the typed output, returning whether it matched. A missing key
/// or a type mismatch reports `out_found = 0` and still returns `Ok`.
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
        let id = match checked_tile_id(&tileset, tile_id) {
            Ok(id) => id,
            Err(status) => return status,
        };
        let value = tileset.tiles[id as usize].properties.get(&key);
        let found = value.map(extract).unwrap_or(false);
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
pub unsafe extern "C" fn acacia_tilemap_tile_property_bool(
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
        match value.as_bool() {
            Some(v) => {
                unsafe { *out_value = u8::from(v) };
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
/// `key_ptr` must point to `key_len` readable bytes; `out_value` must be a
/// valid, writable `i64` pointer and `out_found` a writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_property_i64(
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
        match value.as_integer() {
            Some(v) => {
                unsafe { *out_value = v };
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
/// `key_ptr` must point to `key_len` readable bytes; `out_value` must be a
/// valid, writable `f64` pointer and `out_found` a writable `u8` pointer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_property_f64(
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
        match value.as_float() {
            Some(v) => {
                unsafe { *out_value = v };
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
/// `key_ptr` must point to `key_len` readable bytes; `out_buf` must point to
/// at least `buf_len` writable bytes (it may be null only when `buf_len` is
/// 0); `out_len` and `out_found` must be valid, writable pointers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn acacia_tilemap_tile_property_string(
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
    if buf_len < 0 {
        set_last_error("negative property buffer length");
        return StatusCode::InvalidArgument;
    }
    if out_buf.is_null() && buf_len != 0 {
        set_last_error("null property buffer with non-zero length");
        return StatusCode::InvalidArgument;
    }
    let key = match unsafe { property_key(key_ptr, key_len) } {
        Ok(key) => key,
        Err(status) => return status,
    };
    unsafe { *out_len = 0 };
    tile_property(entity, tile_id, key, out_found, |value| {
        match value.as_str() {
            Some(s) => {
                let bytes = s.as_bytes();
                unsafe {
                    *out_len = bytes.len() as i32;
                    if buf_len as usize >= bytes.len() && !bytes.is_empty() {
                        std::ptr::copy_nonoverlapping(bytes.as_ptr(), out_buf, bytes.len());
                    }
                }
                true
            }
            None => false,
        }
    })
}
