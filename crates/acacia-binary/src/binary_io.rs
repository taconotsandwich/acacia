//! Shared low-level binary read/write primitives for the hand-rolled loader
//! formats (binary catalog, runtime manifest) and persistence documents.
//!
//! Everything here is little-endian, length-prefixed, and bounds-checked. Every
//! reader advances `pos` on success and returns [`crate::BinaryError::Deserialize`] on a
//! short or malformed buffer, so a truncated file can never read past its end.
//! Every length-prefixed writer returns [`crate::BinaryError::Length`] and leaves
//! the buffer unchanged when a length does not fit its prefix.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;
use scroll::{Pread, ctx::TryFromCtx};

// ---------------------------------------------------------------------------
// Length and count prefixes
// ---------------------------------------------------------------------------

/// Convert `len` to a `u16` length or count prefix; `what` names the value in
/// the [`crate::BinaryError::Length`] returned when it does not fit.
pub fn checked_u16_len(len: usize, what: &'static str) -> Result<u16, crate::BinaryError> {
    u16::try_from(len).map_err(|_| crate::BinaryError::Length {
        what,
        len,
        max: u16::MAX.into(),
    })
}

/// Convert `len` to a `u32` length or count prefix; `what` names the value in
/// the [`crate::BinaryError::Length`] returned when it does not fit.
pub fn checked_u32_len(len: usize, what: &'static str) -> Result<u32, crate::BinaryError> {
    u32::try_from(len).map_err(|_| crate::BinaryError::Length {
        what,
        len,
        max: u32::MAX,
    })
}

// ---------------------------------------------------------------------------
// Length-prefixed strings (u16 LE length, then UTF-8 bytes)
// ---------------------------------------------------------------------------

pub fn write_str(buf: &mut Vec<u8>, s: &str) -> Result<(), crate::BinaryError> {
    let len = checked_u16_len(s.len(), "string")?;
    write_u16(buf, len);
    buf.extend_from_slice(s.as_bytes());
    Ok(())
}

pub fn read_str<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a str, crate::BinaryError> {
    let len = read_u16(bytes, pos)? as usize;
    let end = *pos + len;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: string extends past end of buffer".to_string(),
        ));
    }
    let s = core::str::from_utf8(&bytes[*pos..end]).map_err(|e| {
        crate::BinaryError::Deserialize(format!("binary io: invalid utf-8 in string: {e}"))
    })?;
    *pos = end;
    Ok(s)
}

// ---------------------------------------------------------------------------
// Length-prefixed strings (u32 LE length, then UTF-8 bytes)
//
// Use for arbitrary-length strings that may exceed the 64 KiB ceiling of the
// u16-prefixed `write_str`/`read_str` pair above.
// ---------------------------------------------------------------------------

pub fn write_str32(buf: &mut Vec<u8>, s: &str) -> Result<(), crate::BinaryError> {
    let len = checked_u32_len(s.len(), "str32")?;
    buf.extend_from_slice(&len.to_le_bytes());
    buf.extend_from_slice(s.as_bytes());
    Ok(())
}

pub fn read_str32<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a str, crate::BinaryError> {
    let len = read_u32(bytes, pos)? as usize;
    // A u32 length can overflow `pos + len` on 32-bit targets such as wasm32.
    let end = pos
        .checked_add(len)
        .filter(|end| *end <= bytes.len())
        .ok_or_else(|| {
            crate::BinaryError::Deserialize(
                "binary io: str32 extends past end of buffer".to_string(),
            )
        })?;
    let s = core::str::from_utf8(&bytes[*pos..end]).map_err(|e| {
        crate::BinaryError::Deserialize(format!("binary io: invalid utf-8 in str32: {e}"))
    })?;
    *pos = end;
    Ok(s)
}

// ---------------------------------------------------------------------------
// Fixed-width little-endian integers
// ---------------------------------------------------------------------------

fn read_le<'a, T>(bytes: &'a [u8], pos: &mut usize, kind: &str) -> Result<T, crate::BinaryError>
where
    T: TryFromCtx<'a, scroll::Endian, Error = scroll::Error>,
{
    bytes.gread_with(pos, scroll::LE).map_err(|_| {
        crate::BinaryError::Deserialize(format!(
            "binary io: unexpected end of buffer reading {kind}"
        ))
    })
}

pub fn write_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn write_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[cfg(any(feature = "authoring", test))]
pub fn write_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_u8(bytes: &[u8], pos: &mut usize) -> Result<u8, crate::BinaryError> {
    read_le(bytes, pos, "u8")
}

pub fn read_u16(bytes: &[u8], pos: &mut usize) -> Result<u16, crate::BinaryError> {
    read_le(bytes, pos, "u16")
}

pub fn read_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, crate::BinaryError> {
    read_le(bytes, pos, "u32")
}

pub fn read_u64(bytes: &[u8], pos: &mut usize) -> Result<u64, crate::BinaryError> {
    read_le(bytes, pos, "u64")
}

pub fn write_i64(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_i64(bytes: &[u8], pos: &mut usize) -> Result<i64, crate::BinaryError> {
    read_le(bytes, pos, "i64")
}

// ---------------------------------------------------------------------------
// Raw byte runs (the caller supplies the length)
// ---------------------------------------------------------------------------

/// Read `len` bytes borrowed from `bytes`, leaving `pos` unchanged on a short
/// buffer.
pub fn read_bytes<'a>(
    bytes: &'a [u8],
    pos: &mut usize,
    len: usize,
) -> Result<&'a [u8], crate::BinaryError> {
    let run = pos
        .checked_add(len)
        .and_then(|end| bytes.get(*pos..end))
        .ok_or_else(|| {
            crate::BinaryError::Deserialize(format!(
                "binary io: {len} byte(s) extend past end of buffer"
            ))
        })?;
    *pos += len;
    Ok(run)
}

// ---------------------------------------------------------------------------
// Booleans (single byte, 0 or 1; any other value is rejected)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_bool(buf: &mut Vec<u8>, v: bool) {
    buf.push(u8::from(v));
}

pub fn read_bool(bytes: &[u8], pos: &mut usize) -> Result<bool, crate::BinaryError> {
    match bytes.get(*pos).copied() {
        Some(0) => {
            *pos += 1;
            Ok(false)
        }
        Some(1) => {
            *pos += 1;
            Ok(true)
        }
        Some(value) => Err(crate::BinaryError::Deserialize(format!(
            "binary io: invalid bool byte: {value}"
        ))),
        None => Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading bool".to_string(),
        )),
    }
}

// ---------------------------------------------------------------------------
// 32-bit floats (4 bytes LE)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_f32(buf: &mut Vec<u8>, v: f32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_f32(bytes: &[u8], pos: &mut usize) -> Result<f32, crate::BinaryError> {
    read_le(bytes, pos, "f32")
}

// ---------------------------------------------------------------------------
// 64-bit floats (8 bytes LE)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_f64(buf: &mut Vec<u8>, v: f64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_f64(bytes: &[u8], pos: &mut usize) -> Result<f64, crate::BinaryError> {
    read_le(bytes, pos, "f64")
}

// ---------------------------------------------------------------------------
// Optionals (presence bool, then the value when present)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_opt_str(buf: &mut Vec<u8>, value: Option<&str>) -> Result<(), crate::BinaryError> {
    match value {
        Some(s) => {
            let start = buf.len();
            write_bool(buf, true);
            write_str(buf, s).inspect_err(|_| buf.truncate(start))
        }
        None => {
            write_bool(buf, false);
            Ok(())
        }
    }
}

pub fn read_opt_str(bytes: &[u8], pos: &mut usize) -> Result<Option<String>, crate::BinaryError> {
    if read_bool(bytes, pos)? {
        Ok(Some(read_str(bytes, pos)?.to_owned()))
    } else {
        Ok(None)
    }
}

#[cfg(any(feature = "authoring", test))]
pub fn write_opt_f32(buf: &mut Vec<u8>, value: Option<f32>) {
    match value {
        Some(v) => {
            write_bool(buf, true);
            write_f32(buf, v);
        }
        None => write_bool(buf, false),
    }
}

pub fn read_opt_f32(bytes: &[u8], pos: &mut usize) -> Result<Option<f32>, crate::BinaryError> {
    if read_bool(bytes, pos)? {
        Ok(Some(read_f32(bytes, pos)?))
    } else {
        Ok(None)
    }
}

#[cfg(any(feature = "authoring", test))]
pub fn write_opt_u32(buf: &mut Vec<u8>, value: Option<u32>) {
    match value {
        Some(v) => {
            write_bool(buf, true);
            write_u32(buf, v);
        }
        None => write_bool(buf, false),
    }
}

pub fn read_opt_u32(bytes: &[u8], pos: &mut usize) -> Result<Option<u32>, crate::BinaryError> {
    if read_bool(bytes, pos)? {
        Ok(Some(read_u32(bytes, pos)?))
    } else {
        Ok(None)
    }
}

// ---------------------------------------------------------------------------
// Vectors of strings (u16 count, then each length-prefixed string)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_str_vec(buf: &mut Vec<u8>, values: &[String]) -> Result<(), crate::BinaryError> {
    let start = buf.len();
    write_u16(buf, checked_u16_len(values.len(), "string vec")?);
    for value in values {
        write_str(buf, value).inspect_err(|_| buf.truncate(start))?;
    }
    Ok(())
}

pub fn read_str_vec(bytes: &[u8], pos: &mut usize) -> Result<Vec<String>, crate::BinaryError> {
    let count = read_u16(bytes, pos)? as usize;
    let mut values = Vec::with_capacity(count);
    for _ in 0..count {
        values.push(read_str(bytes, pos)?.to_owned());
    }
    Ok(values)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/binary_io/mod.rs"]
mod tests;
