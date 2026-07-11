//! Variable-size ("dynamic") field wire format: scalars and collections
//! serialized to/from TOML. A leading `-1` length encodes a null
//! collection/string; null is surfaced to TOML through an explicit marker table
//! so `Option<T>` fields round-trip distinctly from an empty collection.

use std::io::Cursor;

use super::cursor::{
    read_exact, read_f32, read_f64, read_i16, read_i32, read_i64, read_i8, read_u16, read_u32,
    read_u64, read_u8, write_i32,
};
use super::hash_collection::{build_hash_collection_index, HashCollectionSpec};
use super::types::{
    toml_to_u64, u64_to_toml, DynamicFieldEntry, DynamicFieldKind, DYNAMIC_TAG_BOOL,
    DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32,
    DYNAMIC_TAG_I64, DYNAMIC_TAG_I8, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32,
    DYNAMIC_TAG_U64, DYNAMIC_TAG_U8, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
};

pub(crate) const NULL_MARKER_KEY: &str = "__acacia_null";

pub(crate) fn null_toml_value() -> toml::Value {
    let mut table = toml::Table::new();
    table.insert(NULL_MARKER_KEY.to_owned(), toml::Value::Boolean(true));
    toml::Value::Table(table)
}

pub(crate) fn is_null_toml_value(value: &toml::Value) -> bool {
    value.as_table().is_some_and(|table| {
        table.len() == 1 && table.get(NULL_MARKER_KEY).and_then(toml::Value::as_bool) == Some(true)
    })
}

/// Convert a TOML field value into the generated binary dynamic-field format.
pub fn dynamic_toml_to_binary(value: &toml::Value, field: &DynamicFieldEntry) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    match field.kind {
        DynamicFieldKind::Scalar => {
            write_dynamic_scalar(&mut bytes, field.value_tag, value)?;
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            if is_null_toml_value(value) {
                write_i32(&mut bytes, -1);
                return Some(bytes);
            }
            let arr = value.as_array()?;
            write_i32(&mut bytes, i32::try_from(arr.len()).ok()?);
            for item in arr {
                write_dynamic_scalar(&mut bytes, field.element_tag, item)?;
            }
        }
        DynamicFieldKind::Dictionary => {
            if is_null_toml_value(value) {
                write_i32(&mut bytes, -1);
                return Some(bytes);
            }
            if field.key_tag == DYNAMIC_TAG_STRING {
                if let Some(table) = value.as_table() {
                    write_i32(&mut bytes, i32::try_from(table.len()).ok()?);
                    for (key, item) in table {
                        write_dynamic_string(&mut bytes, key);
                        write_dynamic_scalar(&mut bytes, field.value_tag, item)?;
                    }
                    return normalize_collection_payload(
                        bytes,
                        HashCollectionSpec::Dictionary {
                            key_tag: field.key_tag,
                            value_tag: field.value_tag,
                        },
                    );
                }
            }

            let arr = value.as_array()?;
            write_i32(&mut bytes, i32::try_from(arr.len()).ok()?);
            for pair in arr {
                let pair = pair.as_array()?;
                if pair.len() != 2 {
                    return None;
                }
                write_dynamic_scalar(&mut bytes, field.key_tag, &pair[0])?;
                write_dynamic_scalar(&mut bytes, field.value_tag, &pair[1])?;
            }
            return normalize_collection_payload(
                bytes,
                HashCollectionSpec::Dictionary {
                    key_tag: field.key_tag,
                    value_tag: field.value_tag,
                },
            );
        }
        DynamicFieldKind::Set => {
            if is_null_toml_value(value) {
                write_i32(&mut bytes, -1);
                return Some(bytes);
            }
            let arr = value.as_array()?;
            write_i32(&mut bytes, i32::try_from(arr.len()).ok()?);
            for item in arr {
                write_dynamic_scalar(&mut bytes, field.element_tag, item)?;
            }
            return normalize_collection_payload(
                bytes,
                HashCollectionSpec::Set {
                    element_tag: field.element_tag,
                },
            );
        }
    }
    Some(bytes)
}

/// Convert generated binary dynamic-field data into a TOML field value.
pub fn dynamic_binary_to_toml(bytes: &[u8], field: &DynamicFieldEntry) -> Option<toml::Value> {
    let mut cursor = Cursor::new(bytes);
    match field.kind {
        DynamicFieldKind::Scalar => {
            let value = read_dynamic_scalar(&mut cursor, field.value_tag)?;
            cursor_at_end(&cursor).then_some(value)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            let count = read_i32(&mut cursor)?;
            if count == -1 {
                return cursor_at_end(&cursor).then(null_toml_value);
            }
            if count < -1 {
                return None;
            }
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(read_dynamic_scalar(&mut cursor, field.element_tag)?);
            }
            cursor_at_end(&cursor).then_some(toml::Value::Array(values))
        }
        DynamicFieldKind::Dictionary => {
            if null_collection_payload(bytes)? {
                return Some(null_toml_value());
            }
            let index = build_hash_collection_index(
                bytes,
                HashCollectionSpec::Dictionary {
                    key_tag: field.key_tag,
                    value_tag: field.value_tag,
                },
            )
            .ok()?;

            if field.key_tag == DYNAMIC_TAG_STRING {
                let mut table = toml::Table::new();
                for entry in index.entries {
                    let key = read_scalar_slice(bytes.get(entry.key)?, field.key_tag)?
                        .as_str()?
                        .to_owned();
                    let value = read_scalar_slice(bytes.get(entry.value?)?, field.value_tag)?;
                    table.insert(key, value);
                }
                if table.len() == 1
                    && table.get(NULL_MARKER_KEY).and_then(toml::Value::as_bool) == Some(true)
                {
                    let value = table.remove(NULL_MARKER_KEY)?;
                    return Some(toml::Value::Array(vec![toml::Value::Array(vec![
                        toml::Value::String(NULL_MARKER_KEY.to_owned()),
                        value,
                    ])]));
                }
                return Some(toml::Value::Table(table));
            }

            let mut pairs = Vec::with_capacity(index.entries.len());
            for entry in index.entries {
                let key = read_scalar_slice(bytes.get(entry.key)?, field.key_tag)?;
                let value = read_scalar_slice(bytes.get(entry.value?)?, field.value_tag)?;
                pairs.push(toml::Value::Array(vec![key, value]));
            }
            Some(toml::Value::Array(pairs))
        }
        DynamicFieldKind::Set => {
            if null_collection_payload(bytes)? {
                return Some(null_toml_value());
            }
            let index = build_hash_collection_index(
                bytes,
                HashCollectionSpec::Set {
                    element_tag: field.element_tag,
                },
            )
            .ok()?;
            let values = index
                .entries
                .into_iter()
                .map(|entry| read_scalar_slice(bytes.get(entry.key)?, field.element_tag))
                .collect::<Option<Vec<_>>>()?;
            Some(toml::Value::Array(values))
        }
    }
}

fn normalize_collection_payload(bytes: Vec<u8>, spec: HashCollectionSpec) -> Option<Vec<u8>> {
    let index = build_hash_collection_index(&bytes, spec).ok()?;
    let mut normalized = Vec::with_capacity(bytes.len());
    write_i32(&mut normalized, i32::try_from(index.entries.len()).ok()?);
    for entry in index.entries {
        normalized.extend_from_slice(bytes.get(entry.key)?);
        if let Some(value) = entry.value {
            normalized.extend_from_slice(bytes.get(value)?);
        }
    }
    Some(normalized)
}

fn null_collection_payload(bytes: &[u8]) -> Option<bool> {
    let count = i32::from_le_bytes(bytes.get(..4)?.try_into().ok()?);
    match count {
        -1 => Some(bytes.len() == 4),
        count if count < -1 => None,
        _ => Some(false),
    }
}

fn cursor_at_end(cursor: &Cursor<&[u8]>) -> bool {
    cursor.position() as usize == cursor.get_ref().len()
}

fn read_scalar_slice(bytes: &[u8], tag: u8) -> Option<toml::Value> {
    let mut cursor = Cursor::new(bytes);
    let value = read_dynamic_scalar(&mut cursor, tag)?;
    cursor_at_end(&cursor).then_some(value)
}

fn write_dynamic_scalar(out: &mut Vec<u8>, tag: u8, value: &toml::Value) -> Option<()> {
    match tag {
        DYNAMIC_TAG_F32 => {
            let v = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))? as f32;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_I32 => {
            let v = i32::try_from(value.as_integer()?).ok()?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_BOOL => {
            out.push(if value.as_bool()? { 1 } else { 0 });
        }
        DYNAMIC_TAG_F64 => {
            let v = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_I64 => {
            out.extend_from_slice(&value.as_integer()?.to_le_bytes());
        }
        DYNAMIC_TAG_I16 => {
            let v = i16::try_from(value.as_integer()?).ok()?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_U32 => {
            let v = u32::try_from(value.as_integer()?).ok()?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_U64 => {
            let v = toml_to_u64(value)?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_U8 => {
            let v = u8::try_from(value.as_integer()?).ok()?;
            out.push(v);
        }
        DYNAMIC_TAG_STRING => {
            if is_null_toml_value(value) {
                write_i32(out, -1);
            } else {
                write_dynamic_string(out, value.as_str()?);
            }
        }
        DYNAMIC_TAG_I8 => {
            let v = i8::try_from(value.as_integer()?).ok()?;
            out.push(v as u8);
        }
        DYNAMIC_TAG_U16 => {
            let v = u16::try_from(value.as_integer()?).ok()?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_CHAR => {
            let v = if let Some(value) = value.as_integer() {
                u16::try_from(value).ok()?
            } else {
                let mut chars = value.as_str()?.chars();
                let ch = chars.next()?;
                if chars.next().is_some() {
                    return None;
                }
                u16::try_from(ch as u32).ok()?
            };
            out.extend_from_slice(&v.to_le_bytes());
        }
        // Asset refs and node/component refs are a 16-byte UUID, all-zero for an
        // empty (null) reference. This mirrors the fixed-blob ref slot exactly
        // (see `fixed_blob`), so a reference authored as an array element and one
        // stored in a fixed field share a byte-for-byte representation and both
        // flow through the same instantiate-time node-ref remap.
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
            write_dynamic_ref(out, value)?;
        }
        _ => return None,
    }
    Some(())
}

fn read_dynamic_scalar(cursor: &mut Cursor<&[u8]>, tag: u8) -> Option<toml::Value> {
    match tag {
        DYNAMIC_TAG_F32 => Some(toml::Value::Float(read_f32(cursor)? as f64)),
        DYNAMIC_TAG_I32 => Some(toml::Value::Integer(read_i32(cursor)? as i64)),
        DYNAMIC_TAG_BOOL => Some(toml::Value::Boolean(read_u8(cursor)? != 0)),
        DYNAMIC_TAG_F64 => Some(toml::Value::Float(read_f64(cursor)?)),
        DYNAMIC_TAG_I64 => Some(toml::Value::Integer(read_i64(cursor)?)),
        DYNAMIC_TAG_I16 => Some(toml::Value::Integer(read_i16(cursor)? as i64)),
        DYNAMIC_TAG_U32 => Some(toml::Value::Integer(read_u32(cursor)? as i64)),
        DYNAMIC_TAG_U64 => {
            let v = read_u64(cursor)?;
            Some(u64_to_toml(v))
        }
        DYNAMIC_TAG_U8 => Some(toml::Value::Integer(read_u8(cursor)? as i64)),
        DYNAMIC_TAG_STRING => read_dynamic_string_value(cursor),
        DYNAMIC_TAG_I8 => Some(toml::Value::Integer(read_i8(cursor)? as i64)),
        DYNAMIC_TAG_U16 => Some(toml::Value::Integer(read_u16(cursor)? as i64)),
        DYNAMIC_TAG_CHAR => {
            let code = read_u16(cursor)? as u32;
            char::from_u32(code).map(|ch| toml::Value::String(ch.to_string()))
        }
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => read_dynamic_ref(cursor),
        _ => None,
    }
}

/// Write one 16-byte world/asset reference element: the raw UUID bytes, or all
/// zero for an empty string or explicit null marker. Other TOML values and
/// malformed UUID strings are rejected, matching strict fixed-blob hydration.
fn write_dynamic_ref(out: &mut Vec<u8>, value: &toml::Value) -> Option<()> {
    let mut bytes = [0u8; 16];
    if !is_null_toml_value(value) {
        let text = value.as_str()?;
        if !text.is_empty() {
            let uuid = uuid::Uuid::parse_str(text).ok()?;
            bytes.copy_from_slice(uuid.as_bytes());
        }
    }
    out.extend_from_slice(&bytes);
    Some(())
}

/// Read one 16-byte world/asset reference element back into a UUID string, or an
/// empty string when the slot is all zero (the null reference).
fn read_dynamic_ref(cursor: &mut Cursor<&[u8]>) -> Option<toml::Value> {
    let bytes = read_exact::<16>(cursor)?;
    if bytes.iter().all(|byte| *byte == 0) {
        Some(toml::Value::String(String::new()))
    } else {
        Some(toml::Value::String(
            uuid::Uuid::from_bytes(bytes).to_string(),
        ))
    }
}

fn write_dynamic_string(out: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    write_i32(out, i32::try_from(bytes.len()).unwrap_or(i32::MAX));
    out.extend_from_slice(bytes);
}

fn read_dynamic_string_value(cursor: &mut Cursor<&[u8]>) -> Option<toml::Value> {
    let len = read_i32(cursor)?;
    if len < 0 {
        return Some(null_toml_value());
    }
    let len = len as usize;
    let pos = cursor.position() as usize;
    let data = cursor.get_ref();
    if pos.checked_add(len)? > data.len() {
        return None;
    }
    let bytes = data[pos..pos + len].to_vec();
    cursor.set_position((pos + len) as u64);
    String::from_utf8(bytes).ok().map(toml::Value::String)
}
