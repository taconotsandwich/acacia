//! Calls into the typed tile property exports, shared by the 2D and 3D
//! FFI tests: both domains export the same signatures.

use acacia_scripting_core::abi::Out;
use acacia_scripting_core::{FfiEntity, StatusCode};

use crate::slot::Slot;

/// A bool, i64 or f64 lookup: entity, tile id, key, then value and found.
pub(crate) type ScalarExport<T> =
    unsafe extern "C" fn(FfiEntity, i32, *const u8, i32, Out<'_, T>, Out<'_, u8>) -> StatusCode;

/// The string lookup: entity, tile id, key, buffer, then length and found.
pub(crate) type StringExport = unsafe extern "C" fn(
    FfiEntity,
    i32,
    *const u8,
    i32,
    *mut u8,
    i32,
    Out<'_, i32>,
    Out<'_, u8>,
) -> StatusCode;

fn key_len(key: &str) -> i32 {
    i32::try_from(key.len()).expect("test keys fit an i32 length")
}

fn found_flag(found: u8) -> bool {
    match found {
        0 => false,
        1 => true,
        other => panic!("found flag {other} is neither 0 nor 1"),
    }
}

/// Calls a scalar lookup with a raw key and returns the value when found.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes unless the export
/// refuses the key before reading it.
pub(crate) unsafe fn scalar_raw<T: Copy + Default>(
    export: ScalarExport<T>,
    entity: FfiEntity,
    tile_id: i32,
    key_ptr: *const u8,
    key_len: i32,
) -> Result<Option<T>, StatusCode> {
    let (mut value, mut found) = (Slot::new(T::default()), Slot::new(u8::MAX));
    // SAFETY: the caller upholds this function's contract.
    let status = unsafe { export(entity, tile_id, key_ptr, key_len, value.out(), found.out()) };
    match status {
        StatusCode::Ok => Ok(found_flag(found.get()).then(|| value.get())),
        status => Err(status),
    }
}

/// Calls a scalar lookup and returns the value when found.
pub(crate) fn scalar<T: Copy + Default>(
    export: ScalarExport<T>,
    entity: FfiEntity,
    tile_id: i32,
    key: &str,
) -> Result<Option<T>, StatusCode> {
    // SAFETY: `key` holds `key_len(key)` readable bytes.
    unsafe { scalar_raw(export, entity, tile_id, key.as_ptr(), key_len(key)) }
}

/// Calls the string lookup with a raw buffer and returns the reported
/// length and found flag.
///
/// # Safety
///
/// `out_buf` must point to `buf_len` writable bytes unless the export
/// refuses the buffer before writing it.
pub(crate) unsafe fn string_raw(
    export: StringExport,
    entity: FfiEntity,
    tile_id: i32,
    key: &str,
    out_buf: *mut u8,
    buf_len: i32,
) -> Result<(i32, u8), StatusCode> {
    let (mut len, mut found) = (Slot::new(-1), Slot::new(u8::MAX));
    // SAFETY: `key` holds `key_len(key)` readable bytes, and the caller
    // upholds this function's contract for the buffer.
    let status = unsafe {
        export(
            entity,
            tile_id,
            key.as_ptr(),
            key_len(key),
            out_buf,
            buf_len,
            len.out(),
            found.out(),
        )
    };
    match status {
        StatusCode::Ok => Ok((len.get(), found.get())),
        status => Err(status),
    }
}

/// Calls the string lookup into `buf`, or with a null buffer to probe the
/// length, and returns the reported length and found flag.
pub(crate) fn string(
    export: StringExport,
    entity: FfiEntity,
    tile_id: i32,
    key: &str,
    buf: Option<&mut [u8]>,
) -> Result<(i32, u8), StatusCode> {
    let (out_buf, buf_len) = match buf {
        Some(buf) => (
            buf.as_mut_ptr(),
            i32::try_from(buf.len()).expect("test buffers fit an i32 length"),
        ),
        None => (std::ptr::null_mut(), 0),
    };
    // SAFETY: `out_buf` is `buf`, which holds `buf_len` writable bytes, or
    // null with a zero length.
    unsafe { string_raw(export, entity, tile_id, key, out_buf, buf_len) }
}
