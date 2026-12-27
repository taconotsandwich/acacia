//! Shared boundary readers, writers, and validation helpers for
//! `acacia-animation2d-ffi`.

use acacia_core::AssetId;
use acacia_ffi_abi::{ArgError, IdIn, Out, out_slice, required, utf8};
use acacia_scripting_core::error_buffer::set_last_error;
use acacia_scripting_core::{StatusCode, report};

pub(crate) fn invalid_argument(message: &str) -> StatusCode {
    set_last_error(message);
    StatusCode::InvalidArgument
}

pub(crate) fn parse_bool_byte(value: u8, name: &str) -> Result<bool, StatusCode> {
    match value {
        0 => Ok(false),
        1 => Ok(true),
        _ => Err(invalid_argument(&format!("{name} must be 0 or 1"))),
    }
}

pub(crate) fn parse_asset_id(name: &'static str, ptr: IdIn<'_>) -> Result<AssetId, StatusCode> {
    let bytes = required(ptr).map_err(|err| report(name, err))?;
    Ok(AssetId::from_uuid(uuid::Uuid::from_bytes(*bytes)))
}

/// Read a UTF-8 string argument from `(ptr, len)`. Empty strings (`len == 0`)
/// are accepted even if `ptr` is null.
///
/// # Safety
/// When `len > 0`, `ptr` must point to `len` readable bytes.
pub(crate) unsafe fn read_utf8_arg<'a>(name: &'static str, ptr: *const u8, len: i32) -> Result<&'a str, StatusCode> {
    if len == 0 {
        return Ok("");
    }
    if ptr.is_null() {
        return Err(report(
            name,
            ArgError::Null {
                len: Some(len.max(0) as usize),
            },
        ));
    }
    // SAFETY: Caller upholds that `ptr` points to `len` readable bytes.
    unsafe { utf8(ptr, len) }.map_err(|err| report(name, err))
}

/// Write `text` as UTF-8 bytes into caller storage, always writing the byte
/// length to `out_len`. Returns `Ok` when `text` is empty or fits in `out_cap`,
/// or `InvalidArgument` if `out_cap` is smaller than `text.len()` (after writing
/// the required byte length into `out_len`).
///
/// # Safety
/// `out_ptr` must point to `out_cap` writable bytes when `out_cap > 0` and
/// `out_ptr` is non-null.
pub(crate) unsafe fn write_utf8_out(text: &str, out_ptr: *mut u8, out_cap: i32, out_len: Out<'_, u32>) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    let bytes = text.as_bytes();
    out_len.write(bytes.len() as u32);
    if bytes.is_empty() {
        return StatusCode::Ok;
    }
    if out_ptr.is_null() {
        return report("out_ptr", ArgError::Null { len: Some(bytes.len()) });
    }
    // SAFETY: Caller guarantees `out_ptr` points to `out_cap` writable bytes.
    let out = match unsafe { out_slice(out_ptr, out_cap) } {
        Ok(slice) => slice,
        Err(err) => return report("out_ptr", err),
    };
    if out.len() < bytes.len() {
        set_last_error("output buffer smaller than string");
        return StatusCode::InvalidArgument;
    }
    for (dst, &src) in out.iter_mut().zip(bytes) {
        dst.write(src);
    }
    StatusCode::Ok
}
