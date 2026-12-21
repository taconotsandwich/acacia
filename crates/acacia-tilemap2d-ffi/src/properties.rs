use acacia_ffi_abi::Out;
use acacia_scripting_core::ffi::binary_codec::{
    read_bool_property, read_f64_property, read_i64_property, read_string_property,
};
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::common::{checked_tile_id, loaded_tileset, with_tilemap};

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
        let id = match checked_tile_id(&tileset, tile_id) {
            Ok(id) => id,
            Err(status) => return status,
        };
        if let Some(value) = acacia_tilemap::engine::tilemap2d::tileset_2d_tiles(&tileset)[id as usize]
            .properties
            .get(key)
        {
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
pub unsafe extern "C" fn acacia_tilemap2d_tile_property_bool(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, u8>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
pub unsafe extern "C" fn acacia_tilemap2d_tile_property_i64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, i64>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
pub unsafe extern "C" fn acacia_tilemap2d_tile_property_f64(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, f64>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
pub unsafe extern "C" fn acacia_tilemap2d_tile_property_string(
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
    out_found: Out<'_, u8>,
) -> StatusCode {
    acacia_ffi_abi::guard(|| {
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
