//! Shared low-level binary read/write primitives for the hand-rolled loader
//! formats (binary catalog, runtime manifest).
//!
//! Everything here is little-endian, length-prefixed, and bounds-checked. Every
//! reader advances `pos` on success and returns [`crate::BinaryError::Deserialize`] on a
//! short or malformed buffer, so a truncated file can never read past its end.

use alloc::borrow::ToOwned;
use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

// ---------------------------------------------------------------------------
// Length-prefixed strings (u16 LE length, then UTF-8 bytes)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    buf.extend_from_slice(bytes);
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

#[cfg(any(feature = "typed-payload-encoding", test))]
pub fn write_str32(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
    buf.extend_from_slice(bytes);
}

pub fn read_str32<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a str, crate::BinaryError> {
    let len = read_u32(bytes, pos)? as usize;
    let end = *pos + len;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: str32 extends past end of buffer".to_string(),
        ));
    }
    let s = core::str::from_utf8(&bytes[*pos..end]).map_err(|e| {
        crate::BinaryError::Deserialize(format!("binary io: invalid utf-8 in str32: {e}"))
    })?;
    *pos = end;
    Ok(s)
}

// ---------------------------------------------------------------------------
// Fixed-width little-endian integers
// ---------------------------------------------------------------------------

#[cfg(any(feature = "typed-payload-encoding", test))]
pub fn write_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[cfg(any(feature = "authoring", test))]
pub fn write_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

#[cfg(any(feature = "authoring", test))]
pub fn write_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_u16(bytes: &[u8], pos: &mut usize) -> Result<u16, crate::BinaryError> {
    let end = *pos + 2;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading u16".to_string(),
        ));
    }
    let v = u16::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

pub fn read_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, crate::BinaryError> {
    let end = *pos + 4;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading u32".to_string(),
        ));
    }
    let v = u32::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

pub fn read_u64(bytes: &[u8], pos: &mut usize) -> Result<u64, crate::BinaryError> {
    let end = *pos + 8;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading u64".to_string(),
        ));
    }
    let v = u64::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

#[cfg(any(feature = "authoring", test))]
pub fn write_i64(buf: &mut Vec<u8>, v: i64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_i64(bytes: &[u8], pos: &mut usize) -> Result<i64, crate::BinaryError> {
    let end = *pos + 8;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading i64".to_string(),
        ));
    }
    let v = i64::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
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
    let end = *pos + 4;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading f32".to_string(),
        ));
    }
    let v = f32::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

// ---------------------------------------------------------------------------
// 64-bit floats (8 bytes LE)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_f64(buf: &mut Vec<u8>, v: f64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

pub fn read_f64(bytes: &[u8], pos: &mut usize) -> Result<f64, crate::BinaryError> {
    let end = *pos + 8;
    if end > bytes.len() {
        return Err(crate::BinaryError::Deserialize(
            "binary io: unexpected end of buffer reading f64".to_string(),
        ));
    }
    let v = f64::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

// ---------------------------------------------------------------------------
// Optionals (presence bool, then the value when present)
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
pub fn write_opt_str(buf: &mut Vec<u8>, value: Option<&str>) {
    match value {
        Some(s) => {
            write_bool(buf, true);
            write_str(buf, s);
        }
        None => write_bool(buf, false),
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
pub fn write_str_vec(buf: &mut Vec<u8>, values: &[String]) {
    write_u16(buf, values.len() as u16);
    for value in values {
        write_str(buf, value);
    }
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
