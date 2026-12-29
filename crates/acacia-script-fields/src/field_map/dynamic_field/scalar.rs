use std::io::Cursor;

use super::super::cursor::{
    read_exact, read_f32, read_f64, read_i8, read_i16, read_i32, read_i64, read_u8, read_u16, read_u32, read_u64,
    write_i32,
};
use super::super::types::{
    DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64, DYNAMIC_TAG_I8, DYNAMIC_TAG_I16,
    DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U8, DYNAMIC_TAG_U16,
    DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID,
};
use super::{is_null_value, null_value};

pub(super) fn write_dynamic_scalar(out: &mut Vec<u8>, tag: u8, value: &acacia_binary::Value) -> Option<()> {
    match tag {
        DYNAMIC_TAG_F32 => {
            let mut v = value.as_float().or_else(|| value.as_integer().map(|i| i as f64))? as f32;
            if v == 0.0 {
                v = 0.0;
            } else if v.is_nan() {
                v = f32::NAN;
            }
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
            let mut v = value.as_float().or_else(|| value.as_integer().map(|i| i as f64))?;
            if v == 0.0 {
                v = 0.0;
            } else if v.is_nan() {
                v = f64::NAN;
            }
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
            let v = acacia_binary::value_to_u64(value)?;
            out.extend_from_slice(&v.to_le_bytes());
        }
        DYNAMIC_TAG_VECTOR2 => write_dynamic_float_vector(out, value, 2)?,
        DYNAMIC_TAG_VECTOR3 => write_dynamic_float_vector(out, value, 3)?,
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => write_dynamic_float_vector(out, value, 4)?,
        DYNAMIC_TAG_U8 => {
            let v = u8::try_from(value.as_integer()?).ok()?;
            out.push(v);
        }
        DYNAMIC_TAG_STRING => {
            if is_null_value(value) {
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
        FIELD_TAG_REFERENCE_RID => {
            let rid = if is_null_value(value) {
                0
            } else {
                u64::try_from(value.as_integer()?).ok()?
            };
            if rid > MAX_REFERENCE_RID {
                return None;
            }
            out.extend_from_slice(&rid.to_le_bytes());
        }
        _ => return None,
    }
    Some(())
}

pub(super) fn read_dynamic_scalar(cursor: &mut Cursor<&[u8]>, tag: u8) -> Option<acacia_binary::Value> {
    match tag {
        DYNAMIC_TAG_F32 => Some(acacia_binary::f32_to_value(read_f32(cursor)?)),
        DYNAMIC_TAG_I32 => Some(acacia_binary::Value::Integer(read_i32(cursor)? as i64)),
        DYNAMIC_TAG_BOOL => Some(acacia_binary::Value::Boolean(read_u8(cursor)? != 0)),
        DYNAMIC_TAG_F64 => Some(acacia_binary::Value::Float(read_f64(cursor)?)),
        DYNAMIC_TAG_I64 => Some(acacia_binary::Value::Integer(read_i64(cursor)?)),
        DYNAMIC_TAG_I16 => Some(acacia_binary::Value::Integer(read_i16(cursor)? as i64)),
        DYNAMIC_TAG_U32 => Some(acacia_binary::Value::Integer(read_u32(cursor)? as i64)),
        DYNAMIC_TAG_U64 => {
            let v = read_u64(cursor)?;
            Some(acacia_binary::u64_to_value(v))
        }
        DYNAMIC_TAG_VECTOR2 => read_dynamic_float_vector(cursor, 2),
        DYNAMIC_TAG_VECTOR3 => read_dynamic_float_vector(cursor, 3),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => read_dynamic_float_vector(cursor, 4),
        DYNAMIC_TAG_U8 => Some(acacia_binary::Value::Integer(read_u8(cursor)? as i64)),
        DYNAMIC_TAG_STRING => read_dynamic_string_value(cursor),
        DYNAMIC_TAG_I8 => Some(acacia_binary::Value::Integer(read_i8(cursor)? as i64)),
        DYNAMIC_TAG_U16 => Some(acacia_binary::Value::Integer(read_u16(cursor)? as i64)),
        DYNAMIC_TAG_CHAR => Some(acacia_binary::Value::Integer(read_u16(cursor)? as i64)),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => read_dynamic_ref(cursor),
        FIELD_TAG_REFERENCE_RID => {
            let rid = read_u64(cursor)?;
            (rid <= MAX_REFERENCE_RID).then_some(acacia_binary::Value::Integer(rid as i64))
        }
        _ => None,
    }
}

fn write_dynamic_float_vector(out: &mut Vec<u8>, value: &acacia_binary::Value, component_count: usize) -> Option<()> {
    let components = value
        .as_array()
        .filter(|components| components.len() == component_count)?;
    for component in components {
        let mut component = component
            .as_float()
            .or_else(|| component.as_integer().map(|value| value as f64))? as f32;
        if component == 0.0 {
            component = 0.0;
        } else if component.is_nan() {
            component = f32::NAN;
        }
        out.extend_from_slice(&component.to_le_bytes());
    }
    Some(())
}

fn read_dynamic_float_vector(cursor: &mut Cursor<&[u8]>, component_count: usize) -> Option<acacia_binary::Value> {
    let mut components = Vec::with_capacity(component_count);
    for _ in 0..component_count {
        components.push(acacia_binary::f32_to_value(read_f32(cursor)?));
    }
    Some(acacia_binary::Value::Array(components))
}

/// Write one 16-byte world/asset reference element: the raw UUID bytes, or all
/// zero for an empty string or explicit null marker. Other values and
/// malformed UUID strings are rejected, matching strict fixed-blob hydration.
pub(in super::super) fn write_dynamic_ref(out: &mut Vec<u8>, value: &acacia_binary::Value) -> Option<()> {
    let mut bytes = [0u8; 16];
    if !is_null_value(value) {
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
fn read_dynamic_ref(cursor: &mut Cursor<&[u8]>) -> Option<acacia_binary::Value> {
    let bytes = read_exact::<16>(cursor)?;
    if bytes.iter().all(|byte| *byte == 0) {
        Some(acacia_binary::Value::String(String::new()))
    } else {
        Some(acacia_binary::Value::String(uuid::Uuid::from_bytes(bytes).to_string()))
    }
}

pub(in super::super) fn write_dynamic_string(out: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    write_i32(out, i32::try_from(bytes.len()).unwrap_or(i32::MAX));
    out.extend_from_slice(bytes);
}

fn read_dynamic_string_value(cursor: &mut Cursor<&[u8]>) -> Option<acacia_binary::Value> {
    let len = read_i32(cursor)?;
    if len == -1 {
        return Some(null_value());
    }
    if len < -1 {
        return None;
    }
    let len = len as usize;
    let pos = cursor.position() as usize;
    let data = cursor.get_ref();
    if pos.checked_add(len)? > data.len() {
        return None;
    }
    let bytes = data[pos..pos + len].to_vec();
    cursor.set_position((pos + len) as u64);
    String::from_utf8(bytes).ok().map(acacia_binary::Value::String)
}
