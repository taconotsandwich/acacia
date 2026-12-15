//! Shared property lookup and handle byte-codec FFI helpers over
//! `acacia_binary::Value` and [`SyncHandleTable`].

use core::fmt::Display;

use acacia_binary::Value;

use crate::error_buffer::{report, set_last_error};
use crate::status::StatusCode;
use acacia_ffi_abi::SyncHandleTable;
use acacia_ffi_abi::{ArgError, Out, copy_exact, out_slice, slice, utf8};

/// Rejects an unreadable UTF-8 key or an empty property key.
pub fn property_key(key: Result<&str, ArgError>) -> Result<&str, StatusCode> {
    let key = key.map_err(|err| report("key_ptr", err))?;
    if key.is_empty() {
        set_last_error("property key cannot be empty");
        return Err(StatusCode::InvalidArgument);
    }
    Ok(key)
}

fn finish_property(out_found: Out<'_, u8>, matched: bool) -> StatusCode {
    out_found.write(u8::from(matched));
    StatusCode::Ok
}

/// Looks up a boolean property via `lookup` (`key -> Option<Value>`).
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes (or be null when `key_len`
/// is 0).
pub unsafe fn read_bool_property<F>(
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, u8>,
    out_found: Out<'_, u8>,
    lookup: F,
) -> StatusCode
where
    F: FnOnce(&str, &mut dyn FnMut(&Value) -> bool) -> Result<(), StatusCode>,
{
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: caller ensures `key_ptr` addresses `key_len` readable bytes.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    let mut matched = false;
    let mut out_value = Some(out_value);
    if let Err(status) = lookup(key, &mut |value| {
        if let Some(v) = value.as_bool()
            && let Some(out) = out_value.take()
        {
            out.write(u8::from(v));
            matched = true;
            return true;
        }
        false
    }) {
        return status;
    }
    finish_property(out_found, matched)
}

/// Looks up a signed 64-bit integer property via `lookup`.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes (or be null when `key_len`
/// is 0).
pub unsafe fn read_i64_property<F>(
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, i64>,
    out_found: Out<'_, u8>,
    lookup: F,
) -> StatusCode
where
    F: FnOnce(&str, &mut dyn FnMut(&Value) -> bool) -> Result<(), StatusCode>,
{
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: caller ensures `key_ptr` addresses `key_len` readable bytes.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    let mut matched = false;
    let mut out_value = Some(out_value);
    if let Err(status) = lookup(key, &mut |value| {
        if let Some(v) = value.as_integer()
            && let Some(out) = out_value.take()
        {
            out.write(v);
            matched = true;
            return true;
        }
        false
    }) {
        return status;
    }
    finish_property(out_found, matched)
}

/// Looks up a 64-bit floating-point property via `lookup`.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes (or be null when `key_len`
/// is 0).
pub unsafe fn read_f64_property<F>(
    key_ptr: *const u8,
    key_len: i32,
    out_value: Out<'_, f64>,
    out_found: Out<'_, u8>,
    lookup: F,
) -> StatusCode
where
    F: FnOnce(&str, &mut dyn FnMut(&Value) -> bool) -> Result<(), StatusCode>,
{
    if out_value.is_null() {
        return report("out_value", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: caller ensures `key_ptr` addresses `key_len` readable bytes.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    let mut matched = false;
    let mut out_value = Some(out_value);
    if let Err(status) = lookup(key, &mut |value| {
        if let Some(v) = value.as_float()
            && let Some(out) = out_value.take()
        {
            out.write(v);
            matched = true;
            return true;
        }
        false
    }) {
        return status;
    }
    finish_property(out_found, matched)
}

/// Looks up a UTF-8 string property via `lookup`, using the probe-and-copy
/// convention on `out_buf` / `out_len`.
///
/// # Safety
///
/// `key_ptr` must point to `key_len` readable bytes and `out_buf` to at least
/// `buf_len` writable bytes (either may be null only when its length is 0).
#[allow(clippy::too_many_arguments)]
pub unsafe fn read_string_property<F>(
    key_ptr: *const u8,
    key_len: i32,
    out_buf: *mut u8,
    buf_len: i32,
    mut out_len: Out<'_, i32>,
    out_found: Out<'_, u8>,
    lookup: F,
) -> StatusCode
where
    F: FnOnce(&str, &mut dyn FnMut(&Value) -> bool) -> Result<(), StatusCode>,
{
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    if out_found.is_null() {
        return report("out_found", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `out_buf` addresses `buf_len` writable bytes.
    let out_buf = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
    // SAFETY: caller guarantees `key_ptr` addresses `key_len` readable bytes.
    let key = match property_key(unsafe { utf8(key_ptr, key_len) }) {
        Ok(key) => key,
        Err(status) => return status,
    };
    out_len.reborrow().write(0);
    let mut matched = false;
    if let Err(status) = lookup(key, &mut |value| {
        if let Some(s) = value.as_str() {
            let bytes = s.as_bytes();
            out_len.reborrow().write(bytes.len() as i32);
            let _ = copy_exact(out_buf, bytes);
            matched = true;
            return true;
        }
        false
    }) {
        return status;
    }
    finish_property(out_found, matched)
}

/// Decodes serialized bytes into `table` and returns the new handle, or `0` on
/// failure with the error buffer populated.
///
/// # Safety
///
/// `bytes_ptr` must point to `bytes_len` readable bytes (or be null when
/// `bytes_len` is 0).
pub unsafe fn decode_handle<T, E: Display>(
    table: &SyncHandleTable<T>,
    exhaustion_message: &str,
    bytes_ptr: *const u8,
    bytes_len: i32,
    decode: impl FnOnce(&[u8]) -> Result<T, E>,
) -> u64 {
    // SAFETY: caller guarantees `bytes_ptr` addresses `bytes_len` readable bytes.
    let bytes = match unsafe { slice(bytes_ptr, bytes_len) } {
        Ok(bytes) => bytes,
        Err(err) => {
            report("bytes_ptr", err);
            return 0;
        }
    };
    match decode(bytes) {
        Ok(value) => table.insert_or_error(value, exhaustion_message),
        Err(err) => {
            set_last_error(&err.to_string());
            0
        }
    }
}

/// Encodes an entry in `table` using the probe-and-copy convention.
///
/// # Safety
///
/// `out_buf` must point to `buf_len` writable bytes (or be null when `buf_len`
/// is 0).
pub unsafe fn encode_handle<T, E: Display>(
    table: &SyncHandleTable<T>,
    handle: u64,
    kind: &str,
    out_buf: *mut u8,
    buf_len: i32,
    out_len: Out<'_, i32>,
    encode: impl FnOnce(&mut T) -> Result<Vec<u8>, E>,
) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    // SAFETY: caller guarantees `out_buf` addresses `buf_len` writable bytes.
    let out_buf = match unsafe { out_slice(out_buf, buf_len) } {
        Ok(out) => out,
        Err(err) => return report("out_buf", err),
    };
    let bytes = match table.with_mut_checked(handle, kind, encode) {
        Ok(Ok(bytes)) => bytes,
        Ok(Err(err)) => {
            set_last_error(&format!("{kind} cannot be encoded: {err}"));
            return StatusCode::InternalError;
        }
        Err(err) => return err.into(),
    };
    let Ok(len) = i32::try_from(bytes.len()) else {
        set_last_error(&format!(
            "encoded {kind} is {} bytes, more than an i32 length holds",
            bytes.len()
        ));
        return StatusCode::InvalidArgument;
    };
    out_len.write(len);
    let _ = copy_exact(out_buf, &bytes);
    StatusCode::Ok
}
