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
#[path = "tests/binary_value/mod.rs"]
mod tests;
