//! Hand-rolled binary codec for Acacia's runtime [`Value`](crate::Value) tree.
//!
//! Mirrors `binary_manifest` and `binary_catalog`: a `MAGIC`
//! tag, a `u16` version, then one recursively-encoded value built from the
//! little-endian, length-prefixed, bounds-checked primitives in
//! [`crate::binary_io`]. Each value is a single `u8` tag followed by its
//! payload. Table entries are emitted with their keys in ascending order, so
//! the same logical value always encodes to identical bytes regardless of the
//! map's backing store. Decoding rejects a bad magic, an unknown version, an
//! unknown tag, a truncated payload, and any trailing bytes.
//!
//! The value tree is format-neutral. Authored text is converted before this
//! boundary, so player builds do not carry TOML's DOM, parser, or writer.

use alloc::borrow::ToOwned;
use alloc::format;
#[cfg(any(feature = "authoring", test))]
use alloc::string::String;
use alloc::string::ToString;
use alloc::vec::Vec;

use crate::binary_io::{read_bool, read_f64, read_i64, read_str32, read_u16, read_u32};
#[cfg(any(feature = "authoring", test))]
use crate::binary_io::{write_bool, write_f64, write_i64, write_str32, write_u16, write_u32};
use crate::{Table, Value};

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"AVAL";
const FORMAT_VERSION: u16 = 1;

// Value tag bytes. Every `toml::Value` variant maps to exactly one tag.
const TAG_STRING: u8 = 0;
const TAG_INTEGER: u8 = 1;
const TAG_FLOAT: u8 = 2;
const TAG_BOOLEAN: u8 = 3;
const TAG_DATETIME: u8 = 4;
const TAG_ARRAY: u8 = 5;
const TAG_TABLE: u8 = 6;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

/// Encode a [`Value`] into the length-prefixed binary format.
#[cfg(any(feature = "authoring", test))]
pub fn encode(value: &Value) -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&MAGIC);
    write_u16(&mut buf, FORMAT_VERSION);
    write_value(&mut buf, value);
    buf
}

/// Decode a [`Value`] previously produced by [`encode`].
///
/// Returns [`crate::BinaryError::Deserialize`] on a bad magic, an unsupported version,
/// an unknown value tag, a truncated payload, or trailing bytes after the
/// single top-level value.
pub fn decode(bytes: &[u8]) -> Result<Value, crate::BinaryError> {
    if bytes.len() < 4 || bytes[0..4] != MAGIC {
        return Err(crate::BinaryError::Deserialize(
            "binary value: bad magic".to_string(),
        ));
    }
    let mut pos = 4;

    let version = read_u16(bytes, &mut pos)?;
    if version != FORMAT_VERSION {
        return Err(crate::BinaryError::Deserialize(format!(
            "binary value: unsupported version: {version}"
        )));
    }

    let value = read_value(bytes, &mut pos)?;
    if pos != bytes.len() {
        return Err(crate::BinaryError::Deserialize(format!(
            "binary value: {} trailing byte(s) after complete value",
            bytes.len() - pos
        )));
    }
    Ok(value)
}

// ---------------------------------------------------------------------------
// Recursive value codec
// ---------------------------------------------------------------------------

#[cfg(any(feature = "authoring", test))]
fn write_value(buf: &mut Vec<u8>, value: &Value) {
    match value {
        Value::String(s) => {
            buf.push(TAG_STRING);
            write_str32(buf, s);
        }
        Value::Integer(i) => {
            buf.push(TAG_INTEGER);
            write_i64(buf, *i);
        }
        Value::Float(f) => {
            buf.push(TAG_FLOAT);
            write_f64(buf, *f);
        }
        Value::Boolean(b) => {
            buf.push(TAG_BOOLEAN);
            write_bool(buf, *b);
        }
        Value::Datetime(dt) => {
            buf.push(TAG_DATETIME);
            write_str32(buf, &dt.to_string());
        }
        Value::Array(items) => {
            buf.push(TAG_ARRAY);
            write_u32(buf, items.len() as u32);
            for item in items {
                write_value(buf, item);
            }
        }
        Value::Table(table) => {
            buf.push(TAG_TABLE);
            write_u32(buf, table.len() as u32);
            // Sort by key so the output is deterministic regardless of whether
            // the map preserves insertion order or is already ordered.
            let mut entries: Vec<(&String, &Value)> = table.iter().collect();
            entries.sort_by(|a, b| a.0.cmp(b.0));
            for (key, item) in entries {
                write_str32(buf, key);
                write_value(buf, item);
            }
        }
    }
}

fn read_value(bytes: &[u8], pos: &mut usize) -> Result<Value, crate::BinaryError> {
    let tag = *bytes.get(*pos).ok_or_else(|| {
        crate::BinaryError::Deserialize(
            "binary value: unexpected end of buffer reading tag".to_string(),
        )
    })?;
    *pos += 1;

    match tag {
        TAG_STRING => Ok(Value::String(read_str32(bytes, pos)?.to_owned())),
        TAG_INTEGER => Ok(Value::Integer(read_i64(bytes, pos)?)),
        TAG_FLOAT => Ok(Value::Float(read_f64(bytes, pos)?)),
        TAG_BOOLEAN => Ok(Value::Boolean(read_bool(bytes, pos)?)),
        TAG_DATETIME => {
            let text = read_str32(bytes, pos)?;
            Ok(Value::Datetime(text.to_owned()))
        }
        TAG_ARRAY => {
            let len = read_u32(bytes, pos)? as usize;
            // Do not pre-allocate from the untrusted length; each recursive read
            // is bounds-checked and fails fast on a truncated buffer.
            let mut items = Vec::new();
            for _ in 0..len {
                items.push(read_value(bytes, pos)?);
            }
            Ok(Value::Array(items))
        }
        TAG_TABLE => {
            let len = read_u32(bytes, pos)? as usize;
            let mut table = Table::new();
            for _ in 0..len {
                let key = read_str32(bytes, pos)?.to_owned();
                let value = read_value(bytes, pos)?;
                table.insert(key, value);
            }
            Ok(Value::Table(table))
        }
        other => Err(crate::BinaryError::Deserialize(format!(
            "binary value: unknown value tag: {other}"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Value;
    use alloc::vec;

    fn round_trip(value: &Value) -> Vec<u8> {
        let bytes = encode(value);
        let decoded = decode(&bytes).expect("decode must succeed");
        assert_eq!(&decoded, value);
        bytes
    }

    fn datetime(text: &str) -> Value {
        Value::Datetime(text.to_owned())
    }

    fn header() -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(&MAGIC);
        write_u16(&mut buf, FORMAT_VERSION);
        buf
    }

    #[test]
    fn round_trip_empty_string() {
        round_trip(&Value::String(String::new()));
    }

    #[test]
    fn round_trip_unicode_string() {
        round_trip(&Value::String("héllo · 世界 · 🌲 café".to_string()));
    }

    #[test]
    fn round_trip_string_larger_than_u16_ceiling() {
        let big = "a".repeat(70_000);
        assert!(big.len() > u16::MAX as usize);
        round_trip(&Value::String(big));
    }

    #[test]
    fn round_trip_integers_including_extremes() {
        for v in [0_i64, 1, -1, 42, -42, i64::MIN, i64::MAX] {
            round_trip(&Value::Integer(v));
        }
    }

    #[test]
    fn round_trip_negative_fractional_float() {
        round_trip(&Value::Float(-3.5));
        round_trip(&Value::Float(-0.0009765625));
    }

    #[test]
    fn round_trip_booleans() {
        round_trip(&Value::Boolean(true));
        round_trip(&Value::Boolean(false));
    }

    #[test]
    fn round_trip_datetimes() {
        // Offset date-time, local date, and local time forms.
        round_trip(&datetime("1979-05-27T07:32:00-08:00"));
        round_trip(&datetime("1979-05-27"));
        round_trip(&datetime("07:32:00"));
    }

    #[test]
    fn round_trip_empty_array() {
        round_trip(&Value::Array(Vec::new()));
    }

    #[test]
    fn round_trip_mixed_nested_array() {
        let inner = Value::Array(vec![Value::Integer(-7), Value::Boolean(true)]);
        let value = Value::Array(vec![
            Value::String("mix".to_string()),
            Value::Integer(1),
            Value::Float(2.5),
            Value::Boolean(false),
            inner,
        ]);
        round_trip(&value);
    }

    #[test]
    fn round_trip_empty_table() {
        round_trip(&Value::Table(Table::new()));
    }

    #[test]
    fn round_trip_nested_table() {
        let mut inner = Table::new();
        inner.insert("x".to_string(), Value::Integer(10));
        inner.insert("y".to_string(), Value::Integer(20));

        let mut table = Table::new();
        table.insert("name".to_string(), Value::String("node".to_string()));
        table.insert("enabled".to_string(), Value::Boolean(true));
        table.insert("scale".to_string(), Value::Float(1.5));
        table.insert("nested".to_string(), Value::Table(inner));
        table.insert(
            "tags".to_string(),
            Value::Array(vec![
                Value::String("a".to_string()),
                Value::String("b".to_string()),
            ]),
        );

        round_trip(&Value::Table(table));
    }

    #[test]
    fn encode_is_deterministic_regardless_of_insertion_order() {
        let mut a = Table::new();
        a.insert("alpha".to_string(), Value::Integer(1));
        a.insert("beta".to_string(), Value::Integer(2));
        a.insert("gamma".to_string(), Value::Integer(3));

        let mut b = Table::new();
        b.insert("gamma".to_string(), Value::Integer(3));
        b.insert("alpha".to_string(), Value::Integer(1));
        b.insert("beta".to_string(), Value::Integer(2));

        assert_eq!(encode(&Value::Table(a)), encode(&Value::Table(b)));
    }

    #[test]
    fn decode_rejects_bad_magic() {
        let mut bytes = encode(&Value::Integer(1));
        bytes[0] = b'X';
        let err = decode(&bytes).expect_err("bad magic must fail");
        assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    }

    #[test]
    fn decode_rejects_short_buffer_for_magic() {
        let err = decode(b"AV").expect_err("short magic must fail");
        assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    }

    #[test]
    fn decode_rejects_unsupported_version() {
        let mut bytes = encode(&Value::Integer(1));
        // The u16 version sits directly after the 4-byte magic.
        bytes[4] = 2;
        bytes[5] = 0;
        let err = decode(&bytes).expect_err("bad version must fail");
        assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    }

    #[test]
    fn decode_rejects_unknown_tag() {
        let mut bytes = header();
        bytes.push(99);
        let err = decode(&bytes).expect_err("unknown tag must fail");
        assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    }

    #[test]
    fn decode_rejects_truncated_value() {
        // A table header claiming one entry but carrying no key/value bytes.
        let mut bytes = header();
        bytes.push(TAG_TABLE);
        write_u32(&mut bytes, 1);
        let err = decode(&bytes).expect_err("truncated value must fail");
        assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    }

    #[test]
    fn decode_rejects_trailing_bytes() {
        let mut bytes = encode(&Value::Boolean(true));
        bytes.push(0);
        let err = decode(&bytes).expect_err("trailing bytes must fail");
        assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    }
}
