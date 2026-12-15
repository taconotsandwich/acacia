use alloc::string::ToString;

use acacia_core::ClockId;

use crate::error_buffer::{report, set_last_error};
use crate::status::StatusCode;
use acacia_ffi_abi::{ArgError, Out, out_slice, utf8};

/// Validate and parse a UTF-8 clock name passed over FFI.
///
/// # Safety
/// Caller must ensure `name_ptr` points to `name_len` readable bytes when
/// `name_len > 0`.
pub unsafe fn parse_clock_id(name_ptr: *const u8, name_len: i32) -> Result<ClockId, StatusCode> {
    if name_ptr.is_null() {
        return Err(report("name", ArgError::Null { len: Some(0) }));
    }
    // SAFETY: Caller guarantees `name_ptr` points to `name_len` readable bytes.
    let name = match unsafe { utf8(name_ptr, name_len) } {
        Ok(name) => name,
        Err(err) => return Err(report("name", err)),
    };
    ClockId::new(name).map_err(|err| {
        set_last_error(&err.to_string());
        StatusCode::InvalidArgument
    })
}

/// Write a clock name (`""` when `clock` is `None`) as UTF-8 into caller storage.
///
/// # Safety
/// Caller must ensure `out_ptr` points to `out_cap` writable bytes when any
/// bytes are written, and `out_len` is valid to write.
pub unsafe fn write_clock_name(
    clock: Option<ClockId>,
    out_ptr: *mut u8,
    out_cap: i32,
    out_len: Out<'_, u32>,
) -> StatusCode {
    if out_len.is_null() {
        return report("out_len", ArgError::Null { len: None });
    }
    let name = clock.as_ref().map_or("", ClockId::as_str);
    let bytes = name.as_bytes();
    out_len.write(bytes.len() as u32);
    if bytes.is_empty() {
        return StatusCode::Ok;
    }
    if out_ptr.is_null() {
        return report("out_ptr", ArgError::Null { len: Some(bytes.len()) });
    }
    // SAFETY: Caller guarantees `out_ptr` has `out_cap` writable bytes.
    let out = match unsafe { out_slice(out_ptr, out_cap) } {
        Ok(slice) => slice,
        Err(err) => return report("out_ptr", err),
    };
    if out.len() < bytes.len() {
        set_last_error("output buffer smaller than clock name");
        return StatusCode::InvalidArgument;
    }
    for (dst, &src) in out.iter_mut().zip(bytes) {
        dst.write(src);
    }
    StatusCode::Ok
}
