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

use alloc::format;
use alloc::string::{String, ToString};
use alloc::vec::Vec;

use crate::binary_io::{
    checked_u32_len, read_u16, write_bool, write_f64, write_i64, write_str32, write_u16, write_u32,
};
use crate::{BinaryError, Table, Value};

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

const VALUE_REFERENCE_BIT: u32 = 1 << 31;
const VALUE_REFERENCE_MASK: u32 = VALUE_REFERENCE_BIT - 1;

/// Deepest nesting [`ValueDecode::decode`] will follow before giving up, and
/// the deepest [`encode`] will write, so it never writes a value the reader
/// rejects. The root is level 0.
///
/// Arrays and tables recurse, so a malformed file can otherwise drive the
/// decoder past the stack and abort the process instead of returning an error.
/// The deepest value authored across the fleet nests 6 levels, so this leaves
/// an order of magnitude of headroom while keeping the worst case bounded on
/// wasm, whose stack is far smaller than a desktop thread's.
const MAX_DEPTH: u32 = 64;

// ---------------------------------------------------------------------------
// Public API
// ---------------------------------------------------------------------------

pub trait EntryResolver {
    fn resolve(&self, index: u32) -> Result<&[u8], BinaryError>;
}

/// Decodes one tagged value. Table keys must be strictly ascending by UTF-8
/// bytes, the order [`encode`] writes, so a duplicate or unsorted key is an
/// error rather than a silent overwrite.
pub struct ValueDecode<'r> {
    pub entries: Option<&'r dyn EntryResolver>,
}

impl ValueDecode<'_> {
    pub fn decode(&self, bytes: &[u8], position: &mut usize) -> Result<Value, BinaryError> {
        self.decode_at(bytes, position, 0)
    }

    fn decode_at(
        &self,
        bytes: &[u8],
        position: &mut usize,
        depth: u32,
    ) -> Result<Value, BinaryError> {
        let tag_position = *position;
        if depth > MAX_DEPTH {
            return Err(BinaryError::Deserialize(format!(
                "byte {tag_position}: value nesting exceeds the {MAX_DEPTH} level limit"
            )));
        }
        let tag = read_value_u8(bytes, position, "value tag")?;
        match tag {
            TAG_STRING => Ok(Value::String(self.read_text(bytes, position)?)),
            TAG_INTEGER => Ok(Value::Integer(read_value_i64(bytes, position, "integer")?)),
            TAG_FLOAT => Ok(Value::Float(read_value_f64(bytes, position, "float")?)),
            TAG_BOOLEAN => Ok(Value::Boolean(read_value_bool(bytes, position)?)),
            TAG_DATETIME => Ok(Value::Datetime(self.read_text(bytes, position)?)),
            TAG_ARRAY => {
                let len = read_value_u32(bytes, position, "array length")?;
                let mut values = Vec::new();
                for _ in 0..len {
                    values.push(self.decode_at(bytes, position, depth + 1)?);
                }
                Ok(Value::Array(values))
            }
            TAG_TABLE => {
                let len = read_value_u32(bytes, position, "table length")?;
                let mut table = Table::new();
                // The loop already holds the key it needs to compare against,
                // so keep it here rather than descending the tree for it on
                // every key. `clear` + `push_str` reuses one buffer, so this
                // does not allocate past the longest key.
                let mut previous = String::new();
                for index in 0..len {
                    let key_position = *position;
                    let key = self.read_text(bytes, position)?;
                    if index > 0 && key.as_str() <= previous.as_str() {
                        return Err(BinaryError::Deserialize(format!(
                            "byte {key_position}: table keys are duplicate or not strictly sorted"
                        )));
                    }
                    let value = self.decode_at(bytes, position, depth + 1)?;
                    previous.clear();
                    previous.push_str(&key);
                    table.insert(key, value);
                }
                Ok(Value::Table(table))
            }
            other => Err(BinaryError::Deserialize(format!(
                "byte {tag_position}: unknown value tag {other}"
            ))),
        }
    }

    fn read_text(&self, bytes: &[u8], position: &mut usize) -> Result<String, BinaryError> {
        let length_position = *position;
        let encoded = read_value_u32(bytes, position, "string length or entry index")?;
        let text_bytes = match self.entries {
            Some(entries) if encoded & VALUE_REFERENCE_BIT != 0 => entries
                .resolve(encoded & VALUE_REFERENCE_MASK)
                .map_err(|error| {
                    BinaryError::Deserialize(format!("byte {length_position}: {error}"))
                })?,
            _ => {
                let len = usize::try_from(encoded).map_err(|_| {
                    BinaryError::Deserialize(format!(
                        "byte {length_position}: inline string length is not addressable"
                    ))
                })?;
                read_value_bytes(bytes, position, len, "inline string")?
            }
        };
        core::str::from_utf8(text_bytes)
            .map(ToString::to_string)
            .map_err(|error| {
                BinaryError::Deserialize(format!(
                    "byte {length_position}: string is not UTF-8: {error}"
                ))
            })
    }
}

/// Encode a [`Value`] into the length-prefixed binary format.
///
/// Returns [`BinaryError::Length`] if a string holds more than `u32::MAX`
/// bytes, or an array or table more than `u32::MAX` entries, which its `u32`
/// prefix cannot represent, and [`BinaryError::Serialize`] if the value nests
/// deeper than the 64 levels the reader follows.
pub fn encode(value: &Value) -> Result<Vec<u8>, BinaryError> {
    let mut buf = header();
    write_value(&mut buf, value, 0)?;
    Ok(buf)
}

/// Encode a [`Table`] as the root value: the same bytes as [`encode`] of
/// `Value::Table`, without cloning the table into a [`Value`] first.
///
/// Returns the same errors as [`encode`].
pub fn encode_table(table: &Table) -> Result<Vec<u8>, BinaryError> {
    let mut buf = header();
    write_table(&mut buf, table, 0)?;
    Ok(buf)
}

/// Decode a [`Value`] previously produced by [`encode`].
///
/// Returns [`crate::BinaryError::Deserialize`] on a bad magic, an unsupported version,
/// an unknown value tag, a truncated payload, a duplicate or unsorted table
/// key, or trailing bytes after the single top-level value.
pub fn decode(bytes: &[u8]) -> Result<Value, BinaryError> {
    if bytes.len() < 4 || bytes[0..4] != MAGIC {
        return Err(BinaryError::Deserialize(
            "binary value: bad magic".to_string(),
        ));
    }
    let mut pos = 4;

    let version = read_u16(bytes, &mut pos)?;
    if version != FORMAT_VERSION {
        return Err(BinaryError::Deserialize(format!(
            "binary value: unsupported version {version}; expected {FORMAT_VERSION}"
        )));
    }

    let value = ValueDecode { entries: None }.decode(bytes, &mut pos)?;
    if pos != bytes.len() {
        return Err(BinaryError::Deserialize(format!(
            "binary value: {} trailing byte(s) after complete value",
            bytes.len() - pos
        )));
    }
    Ok(value)
}

/// Decode a payload whose root value must be a [`Table`], such as one written
/// by [`encode_table`].
///
/// Returns [`crate::BinaryError::Deserialize`] for everything [`decode`]
/// rejects, and for a root value that is not a table.
pub fn decode_table(bytes: &[u8]) -> Result<Table, BinaryError> {
    match decode(bytes)? {
        Value::Table(table) => Ok(table),
        _ => Err(BinaryError::Deserialize(
            "binary value: root value is not a table".to_string(),
        )),
    }
}

// ---------------------------------------------------------------------------
// Recursive value codec
// ---------------------------------------------------------------------------

fn header() -> Vec<u8> {
    let mut buf = Vec::new();
    buf.extend_from_slice(&MAGIC);
    write_u16(&mut buf, FORMAT_VERSION);
    buf
}

fn write_value(buf: &mut Vec<u8>, value: &Value, depth: u32) -> Result<(), BinaryError> {
    if depth > MAX_DEPTH {
        return Err(BinaryError::Serialize(format!(
            "value nesting exceeds the {MAX_DEPTH} level limit"
        )));
    }
    match value {
        Value::String(s) => {
            buf.push(TAG_STRING);
            write_str32(buf, s)?;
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
            write_str32(buf, &dt.to_string())?;
        }
        Value::Array(items) => {
            buf.push(TAG_ARRAY);
            write_u32(buf, checked_u32_len(items.len(), "array")?);
            for item in items {
                write_value(buf, item, depth + 1)?;
            }
        }
        Value::Table(table) => write_table(buf, table, depth)?,
    }
    Ok(())
}

fn write_table(buf: &mut Vec<u8>, table: &Table, depth: u32) -> Result<(), BinaryError> {
    buf.push(TAG_TABLE);
    write_u32(buf, checked_u32_len(table.len(), "table")?);
    // Sort by key so the output is deterministic regardless of whether
    // the map preserves insertion order or is already ordered.
    let mut entries: Vec<(&String, &Value)> = table.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    for (key, item) in entries {
        write_str32(buf, key)?;
        write_value(buf, item, depth + 1)?;
    }
    Ok(())
}

fn read_value_bool(bytes: &[u8], position: &mut usize) -> Result<bool, BinaryError> {
    let value_position = *position;
    match read_value_u8(bytes, position, "boolean")? {
        0 => Ok(false),
        1 => Ok(true),
        value => Err(BinaryError::Deserialize(format!(
            "byte {value_position}: invalid boolean byte {value}"
        ))),
    }
}

fn read_value_u8(bytes: &[u8], position: &mut usize, label: &str) -> Result<u8, BinaryError> {
    Ok(read_value_bytes(bytes, position, 1, label)?[0])
}

fn read_value_u32(bytes: &[u8], position: &mut usize, label: &str) -> Result<u32, BinaryError> {
    Ok(u32::from_le_bytes(
        read_value_bytes(bytes, position, 4, label)?
            .try_into()
            .unwrap(),
    ))
}

fn read_value_i64(bytes: &[u8], position: &mut usize, label: &str) -> Result<i64, BinaryError> {
    Ok(i64::from_le_bytes(
        read_value_bytes(bytes, position, 8, label)?
            .try_into()
            .unwrap(),
    ))
}

fn read_value_f64(bytes: &[u8], position: &mut usize, label: &str) -> Result<f64, BinaryError> {
    Ok(f64::from_le_bytes(
        read_value_bytes(bytes, position, 8, label)?
            .try_into()
            .unwrap(),
    ))
}

fn read_value_bytes<'a>(
    bytes: &'a [u8],
    position: &mut usize,
    len: usize,
    label: &str,
) -> Result<&'a [u8], BinaryError> {
    let start = *position;
    let end = start.checked_add(len).ok_or_else(|| {
        BinaryError::Deserialize(format!("byte {start}: {label} range overflows"))
    })?;
    let value = bytes.get(start..end).ok_or_else(|| {
        BinaryError::Deserialize(format!(
            "byte {start}: truncated {label}; need {len} byte(s), have {}",
            bytes.len().saturating_sub(start)
        ))
    })?;
    *position = end;
    Ok(value)
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/binary_value/mod.rs"]
mod tests;
