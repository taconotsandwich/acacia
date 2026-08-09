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
mod tests {
    use super::*;
    use alloc::vec;

    #[test]
    fn primitive_round_trip() {
        let mut buf = Vec::new();
        write_u16(&mut buf, 0x1234);
        write_u32(&mut buf, 0x89AB_CDEF);
        write_u64(&mut buf, 0x0123_4567_89AB_CDEF);
        write_str(&mut buf, "primitive");

        let mut pos = 0;
        assert_eq!(read_u16(&buf, &mut pos).unwrap(), 0x1234);
        assert_eq!(read_u32(&buf, &mut pos).unwrap(), 0x89AB_CDEF);
        assert_eq!(read_u64(&buf, &mut pos).unwrap(), 0x0123_4567_89AB_CDEF);
        assert_eq!(read_str(&buf, &mut pos).unwrap(), "primitive");
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn bool_round_trip() {
        let mut buf = Vec::new();
        write_bool(&mut buf, true);
        write_bool(&mut buf, false);

        let mut pos = 0;
        assert!(read_bool(&buf, &mut pos).unwrap());
        assert!(!read_bool(&buf, &mut pos).unwrap());
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn bool_rejects_invalid_byte() {
        let buf = [2u8];
        let mut pos = 0;
        let err = read_bool(&buf, &mut pos).expect_err("invalid bool byte must fail");
        assert!(err.to_string().contains("invalid bool"));
    }

    #[test]
    fn f32_round_trip() {
        let mut buf = Vec::new();
        write_f32(&mut buf, 42.5);
        let mut pos = 0;
        assert_eq!(read_f32(&buf, &mut pos).unwrap(), 42.5);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn f32_truncated_errors() {
        let buf = [0u8, 0u8];
        let mut pos = 0;
        let err = read_f32(&buf, &mut pos).expect_err("short f32 must fail");
        assert!(err.to_string().contains("f32"));
    }

    #[test]
    fn i64_round_trip() {
        let mut buf = Vec::new();
        write_i64(&mut buf, 0);
        write_i64(&mut buf, -1);
        write_i64(&mut buf, 1234567890);
        write_i64(&mut buf, i64::MIN);
        write_i64(&mut buf, i64::MAX);

        let mut pos = 0;
        assert_eq!(read_i64(&buf, &mut pos).unwrap(), 0);
        assert_eq!(read_i64(&buf, &mut pos).unwrap(), -1);
        assert_eq!(read_i64(&buf, &mut pos).unwrap(), 1234567890);
        assert_eq!(read_i64(&buf, &mut pos).unwrap(), i64::MIN);
        assert_eq!(read_i64(&buf, &mut pos).unwrap(), i64::MAX);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn i64_truncated_errors() {
        let buf = [0u8, 0u8, 0u8];
        let mut pos = 0;
        let err = read_i64(&buf, &mut pos).expect_err("short i64 must fail");
        assert!(err.to_string().contains("i64"));
    }

    #[test]
    fn f64_round_trip() {
        let mut buf = Vec::new();
        write_f64(&mut buf, 0.0);
        write_f64(&mut buf, -2.5);
        write_f64(&mut buf, core::f64::consts::PI);

        let mut pos = 0;
        assert_eq!(read_f64(&buf, &mut pos).unwrap(), 0.0);
        assert_eq!(read_f64(&buf, &mut pos).unwrap(), -2.5);
        assert_eq!(read_f64(&buf, &mut pos).unwrap(), core::f64::consts::PI);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn f64_truncated_errors() {
        let buf = [0u8; 4];
        let mut pos = 0;
        let err = read_f64(&buf, &mut pos).expect_err("short f64 must fail");
        assert!(err.to_string().contains("f64"));
    }

    #[test]
    fn str32_round_trip() {
        let big = "z".repeat(70_000);
        let mut buf = Vec::new();
        write_str32(&mut buf, "");
        write_str32(&mut buf, "str32 value");
        write_str32(&mut buf, &big);

        let mut pos = 0;
        assert_eq!(read_str32(&buf, &mut pos).unwrap(), "");
        assert_eq!(read_str32(&buf, &mut pos).unwrap(), "str32 value");
        assert_eq!(read_str32(&buf, &mut pos).unwrap(), big);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn str32_truncated_errors() {
        let mut buf = Vec::new();
        write_str32(&mut buf, "truncated");
        buf.truncate(buf.len() - 1);

        let mut pos = 0;
        let err = read_str32(&buf, &mut pos).expect_err("truncated str32 must fail");
        assert!(err.to_string().contains("buffer"));
    }

    #[test]
    fn opt_str_round_trip() {
        let mut buf = Vec::new();
        write_opt_str(&mut buf, Some("hello"));
        write_opt_str(&mut buf, None);

        let mut pos = 0;
        assert_eq!(
            read_opt_str(&buf, &mut pos).unwrap(),
            Some("hello".to_string())
        );
        assert_eq!(read_opt_str(&buf, &mut pos).unwrap(), None);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn opt_f32_round_trip() {
        let mut buf = Vec::new();
        write_opt_f32(&mut buf, Some(1.25));
        write_opt_f32(&mut buf, None);

        let mut pos = 0;
        assert_eq!(read_opt_f32(&buf, &mut pos).unwrap(), Some(1.25));
        assert_eq!(read_opt_f32(&buf, &mut pos).unwrap(), None);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn opt_u32_round_trip() {
        let mut buf = Vec::new();
        write_opt_u32(&mut buf, Some(7));
        write_opt_u32(&mut buf, None);

        let mut pos = 0;
        assert_eq!(read_opt_u32(&buf, &mut pos).unwrap(), Some(7));
        assert_eq!(read_opt_u32(&buf, &mut pos).unwrap(), None);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn str_vec_round_trip() {
        let values = vec!["a".to_string(), "bb".to_string(), "ccc".to_string()];
        let mut buf = Vec::new();
        write_str_vec(&mut buf, &values);

        let mut pos = 0;
        assert_eq!(read_str_vec(&buf, &mut pos).unwrap(), values);
        assert_eq!(pos, buf.len());
    }

    #[test]
    fn str_vec_truncated_errors() {
        let mut buf = Vec::new();
        write_str_vec(&mut buf, &["only".to_string()]);
        buf.truncate(buf.len() - 1);

        let mut pos = 0;
        let err = read_str_vec(&buf, &mut pos).expect_err("truncated str vec must fail");
        assert!(err.to_string().contains("buffer"));
    }
}
