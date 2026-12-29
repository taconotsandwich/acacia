//! Fixed-layout field blob <-> TOML conversion: each [`FieldEntry`]'s
//! `type_tag` selects a fixed-size little-endian slot in the blob and the
//! matching value type. Out-of-range offsets are skipped.

use super::types::{
    DYNAMIC_TAG_CHAR, DYNAMIC_TAG_I8, DYNAMIC_TAG_U16, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF,
    FIELD_TAG_REFERENCE_RID, FieldEntry, MAX_REFERENCE_RID, u64_to_value, value_to_u64,
};

/// Serialize a field blob to a value table using field metadata.
/// Each field is written as a named TOML key with the appropriate value type.
pub fn blob_to_value_table(blob: &[u8], fields: &[FieldEntry]) -> acacia_binary::Table {
    let mut table = acacia_binary::Table::new();
    for field in fields {
        let offset = field.ecs_offset as usize;
        let value = match field.type_tag {
            0 => {
                // f32
                if offset + 4 <= blob.len() {
                    let v = f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    acacia_binary::Value::Float(v as f64)
                } else {
                    continue;
                }
            }
            1 => {
                // i32
                if offset + 4 <= blob.len() {
                    let v = i32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    acacia_binary::Value::Integer(v as i64)
                } else {
                    continue;
                }
            }
            2 => {
                // bool (u8)
                if offset < blob.len() {
                    acacia_binary::Value::Boolean(blob[offset] != 0)
                } else {
                    continue;
                }
            }
            3 => {
                // f64
                if offset + 8 <= blob.len() {
                    let v = f64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    acacia_binary::Value::Float(v)
                } else {
                    continue;
                }
            }
            4 => {
                // i64
                if offset + 8 <= blob.len() {
                    let v = i64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    acacia_binary::Value::Integer(v)
                } else {
                    continue;
                }
            }
            5 => {
                // i16
                if offset + 2 <= blob.len() {
                    let v = i16::from_le_bytes(blob[offset..offset + 2].try_into().unwrap());
                    acacia_binary::Value::Integer(v as i64)
                } else {
                    continue;
                }
            }
            6 => {
                // u32
                if offset + 4 <= blob.len() {
                    let v = u32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    acacia_binary::Value::Integer(v as i64)
                } else {
                    continue;
                }
            }
            7 => {
                // u64
                if offset + 8 <= blob.len() {
                    let v = u64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    u64_to_value(v)
                } else {
                    continue;
                }
            }
            8 => {
                // vec2 [f32; 2]
                if offset + 8 <= blob.len() {
                    let x = f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    let y = f32::from_le_bytes(blob[offset + 4..offset + 8].try_into().unwrap());
                    acacia_binary::Value::Array(vec![
                        acacia_binary::Value::Float(x as f64),
                        acacia_binary::Value::Float(y as f64),
                    ])
                } else {
                    continue;
                }
            }
            9 => {
                // vec3 [f32; 3]
                if offset + 12 <= blob.len() {
                    let x = f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    let y = f32::from_le_bytes(blob[offset + 4..offset + 8].try_into().unwrap());
                    let z = f32::from_le_bytes(blob[offset + 8..offset + 12].try_into().unwrap());
                    acacia_binary::Value::Array(vec![
                        acacia_binary::Value::Float(x as f64),
                        acacia_binary::Value::Float(y as f64),
                        acacia_binary::Value::Float(z as f64),
                    ])
                } else {
                    continue;
                }
            }
            10 | 11 => {
                // vec4 / quaternion [f32; 4]
                if offset + 16 <= blob.len() {
                    let x = f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    let y = f32::from_le_bytes(blob[offset + 4..offset + 8].try_into().unwrap());
                    let z = f32::from_le_bytes(blob[offset + 8..offset + 12].try_into().unwrap());
                    let w = f32::from_le_bytes(blob[offset + 12..offset + 16].try_into().unwrap());
                    acacia_binary::Value::Array(vec![
                        acacia_binary::Value::Float(x as f64),
                        acacia_binary::Value::Float(y as f64),
                        acacia_binary::Value::Float(z as f64),
                        acacia_binary::Value::Float(w as f64),
                    ])
                } else {
                    continue;
                }
            }
            12 => {
                // u8 (byte, distinct from bool)
                if offset < blob.len() {
                    acacia_binary::Value::Integer(blob[offset] as i64)
                } else {
                    continue;
                }
            }
            DYNAMIC_TAG_I8 => {
                if offset < blob.len() {
                    acacia_binary::Value::Integer(i8::from_le_bytes([blob[offset]]) as i64)
                } else {
                    continue;
                }
            }
            DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => {
                if offset + 2 <= blob.len() {
                    let value = u16::from_le_bytes(blob[offset..offset + 2].try_into().unwrap());
                    acacia_binary::Value::Integer(value as i64)
                } else {
                    continue;
                }
            }
            // Asset refs and node/component refs are both a 16-byte UUID that
            // serializes to a UUID string (empty when all-zero). They differ only
            // at instantiate time, where node refs get remapped (see load.rs).
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                if offset + 16 <= blob.len() {
                    let mut bytes = [0u8; 16];
                    bytes.copy_from_slice(&blob[offset..offset + 16]);
                    if bytes.iter().all(|byte| *byte == 0) {
                        acacia_binary::Value::String(String::new())
                    } else {
                        acacia_binary::Value::String(uuid::Uuid::from_bytes(bytes).to_string())
                    }
                } else {
                    continue;
                }
            }
            FIELD_TAG_REFERENCE_RID => {
                if offset + 8 <= blob.len() {
                    let rid = u64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    if rid > MAX_REFERENCE_RID {
                        continue;
                    }
                    acacia_binary::Value::Integer(rid as i64)
                } else {
                    continue;
                }
            }
            _ => continue,
        };
        table.insert(field.name.clone(), value);
    }
    table
}

/// Deserialize a value table into a field blob using field metadata.
/// Returns a zeroed blob with values populated from matching TOML keys.
/// Missing keys in the value table leave those bytes as zero (default).
pub fn value_table_to_blob(table: &acacia_binary::Table, fields: &[FieldEntry], blob_size: usize) -> Vec<u8> {
    let mut blob = vec![0u8; blob_size];
    apply_value_table_to_blob(table, fields, &mut blob);
    blob
}

/// Overlay matching TOML keys onto an existing field blob.
pub fn apply_value_table_to_blob(table: &acacia_binary::Table, fields: &[FieldEntry], blob: &mut [u8]) {
    for field in fields {
        let value = match field_value(table, &field.name) {
            Some(v) => v,
            None => continue,
        };
        let offset = field.ecs_offset as usize;
        match field.type_tag {
            0 => {
                // f32
                if let Some(v) = value.as_float().or_else(|| value.as_integer().map(|i| i as f64))
                    && offset + 4 <= blob.len()
                {
                    blob[offset..offset + 4].copy_from_slice(&(v as f32).to_le_bytes());
                }
            }
            1 => {
                // i32
                if let Some(v) = value.as_integer()
                    && offset + 4 <= blob.len()
                {
                    blob[offset..offset + 4].copy_from_slice(&(v as i32).to_le_bytes());
                }
            }
            2 => {
                // bool (u8)
                if let Some(v) = value.as_bool()
                    && offset < blob.len()
                {
                    blob[offset] = if v { 1 } else { 0 };
                }
            }
            3 => {
                // f64
                if let Some(v) = value.as_float().or_else(|| value.as_integer().map(|i| i as f64))
                    && offset + 8 <= blob.len()
                {
                    blob[offset..offset + 8].copy_from_slice(&v.to_le_bytes());
                }
            }
            4 => {
                // i64
                if let Some(v) = value.as_integer()
                    && offset + 8 <= blob.len()
                {
                    blob[offset..offset + 8].copy_from_slice(&v.to_le_bytes());
                }
            }
            5 => {
                // i16
                if let Some(v) = value.as_integer()
                    && offset + 2 <= blob.len()
                {
                    blob[offset..offset + 2].copy_from_slice(&(v as i16).to_le_bytes());
                }
            }
            6 => {
                // u32
                if let Some(v) = value.as_integer()
                    && offset + 4 <= blob.len()
                {
                    blob[offset..offset + 4].copy_from_slice(&(v as u32).to_le_bytes());
                }
            }
            7 => {
                // u64
                if let Some(v) = value_to_u64(value)
                    && offset + 8 <= blob.len()
                {
                    blob[offset..offset + 8].copy_from_slice(&v.to_le_bytes());
                }
            }
            8 => {
                // vec2 [f32; 2]
                if let Some(arr) = value.as_array()
                    && arr.len() >= 2
                    && offset + 8 <= blob.len()
                {
                    for (i, elem) in arr.iter().take(2).enumerate() {
                        if let Some(v) = elem.as_float().or_else(|| elem.as_integer().map(|i| i as f64)) {
                            let off = offset + i * 4;
                            blob[off..off + 4].copy_from_slice(&(v as f32).to_le_bytes());
                        }
                    }
                }
            }
            9 => {
                // vec3 [f32; 3]
                if let Some(arr) = value.as_array()
                    && arr.len() >= 3
                    && offset + 12 <= blob.len()
                {
                    for (i, elem) in arr.iter().take(3).enumerate() {
                        if let Some(v) = elem.as_float().or_else(|| elem.as_integer().map(|i| i as f64)) {
                            let off = offset + i * 4;
                            blob[off..off + 4].copy_from_slice(&(v as f32).to_le_bytes());
                        }
                    }
                }
            }
            10 | 11 => {
                // vec4 / quaternion [f32; 4]
                if let Some(arr) = value.as_array()
                    && arr.len() >= 4
                    && offset + 16 <= blob.len()
                {
                    for (i, elem) in arr.iter().take(4).enumerate() {
                        if let Some(v) = elem.as_float().or_else(|| elem.as_integer().map(|i| i as f64)) {
                            let off = offset + i * 4;
                            blob[off..off + 4].copy_from_slice(&(v as f32).to_le_bytes());
                        }
                    }
                }
            }
            12 => {
                // u8 (byte)
                if let Some(v) = value.as_integer()
                    && offset < blob.len()
                {
                    blob[offset] = v as u8;
                }
            }
            DYNAMIC_TAG_I8 => {
                if let Some(value) = value.as_integer()
                    && let Ok(value) = i8::try_from(value)
                    && offset < blob.len()
                {
                    blob[offset] = value.to_le_bytes()[0];
                }
            }
            DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => {
                if let Some(value) = value.as_integer()
                    && let Ok(value) = u16::try_from(value)
                    && offset + 2 <= blob.len()
                {
                    blob[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
                }
            }
            // Asset refs and node/component refs share the 16-byte UUID layout.
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                if offset + 16 <= blob.len()
                    && let Some(value) = value.as_str()
                {
                    if value.is_empty() {
                        continue;
                    }

                    if let Ok(uuid) = uuid::Uuid::parse_str(value) {
                        blob[offset..offset + 16].copy_from_slice(uuid.as_bytes());
                    }
                }
            }
            FIELD_TAG_REFERENCE_RID => {
                if let Some(rid) = value
                    .as_integer()
                    .and_then(|rid| u64::try_from(rid).ok())
                    .filter(|rid| *rid <= MAX_REFERENCE_RID)
                    && offset + 8 <= blob.len()
                {
                    blob[offset..offset + 8].copy_from_slice(&rid.to_le_bytes());
                }
            }
            _ => {}
        }
    }
}

#[derive(Debug, thiserror::Error)]
pub enum FixedBlobApplyError {
    #[error("fixed script field {field} {expected}")]
    InvalidValue { field: String, expected: &'static str },
    #[error("fixed script field {field} contains an invalid UUID")]
    InvalidUuid {
        field: String,
        #[source]
        source: uuid::Error,
    },
    #[error("fixed script field {field} uses unsupported fixed type tag {tag}")]
    UnsupportedTypeTag { field: String, tag: u8 },
    #[error("fixed script field {field} must contain exactly {expected} numeric components")]
    VectorLengthMismatch { field: String, expected: usize },
    #[error("fixed script field {field} contains a non-finite f32 component")]
    NonFiniteVectorComponent { field: String },
    #[error("fixed script field {field} does not fit the registered blob layout")]
    OutOfBounds { field: String },
}

/// Overlay the fields `table` names onto an existing field blob. A value that
/// does not fit its field, or a number that is not finite, is an error.
pub fn try_apply_value_table_to_blob(
    table: &acacia_binary::Table,
    fields: &[FieldEntry],
    blob: &mut [u8],
) -> Result<(), FixedBlobApplyError> {
    apply_checked_values(table, fields, blob, false)
}

/// [`try_apply_value_table_to_blob`] for the fields a running script held,
/// where a number may be infinite or NaN.
pub fn try_apply_live_value_table_to_blob(
    table: &acacia_binary::Table,
    fields: &[FieldEntry],
    blob: &mut [u8],
) -> Result<(), FixedBlobApplyError> {
    apply_checked_values(table, fields, blob, true)
}

fn apply_checked_values(
    table: &acacia_binary::Table,
    fields: &[FieldEntry],
    blob: &mut [u8],
    live: bool,
) -> Result<(), FixedBlobApplyError> {
    for field in fields {
        let Some(value) = field_value(table, &field.name) else {
            continue;
        };
        let offset = field.ecs_offset as usize;
        match field.type_tag {
            0 => {
                let value =
                    strict_f32(value, field, live)?.ok_or_else(|| field_error(field, "must be a finite f32"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            1 => {
                let value = value
                    .as_integer()
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or_else(|| field_error(field, "must be an i32"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            2 => {
                let value = value.as_bool().ok_or_else(|| field_error(field, "must be a boolean"))?;
                write_strict(blob, offset, &[u8::from(value)], field)?;
            }
            3 => {
                let value = strict_number(value, field)?;
                if !live && !value.is_finite() {
                    return Err(field_error(field, "must be a finite f64"));
                }
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            4 => {
                let value = value.as_integer().ok_or_else(|| field_error(field, "must be an i64"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            5 => {
                let value = value
                    .as_integer()
                    .and_then(|value| i16::try_from(value).ok())
                    .ok_or_else(|| field_error(field, "must be an i16"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            6 => {
                let value = value
                    .as_integer()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| field_error(field, "must be a u32"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            7 => {
                let value = value_to_u64(value).ok_or_else(|| field_error(field, "must be a u64"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            8 => write_strict_vector(blob, offset, value, field, 2, live)?,
            9 => write_strict_vector(blob, offset, value, field, 3, live)?,
            10 | 11 => write_strict_vector(blob, offset, value, field, 4, live)?,
            12 => {
                let value = value
                    .as_integer()
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or_else(|| field_error(field, "must be a u8"))?;
                write_strict(blob, offset, &[value], field)?;
            }
            DYNAMIC_TAG_I8 => {
                let value = value
                    .as_integer()
                    .and_then(|value| i8::try_from(value).ok())
                    .ok_or_else(|| field_error(field, "must be an i8"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => {
                let value = value
                    .as_integer()
                    .and_then(|value| u16::try_from(value).ok())
                    .ok_or_else(|| field_error(field, "must be a u16"))?;
                write_strict(blob, offset, &value.to_le_bytes(), field)?;
            }
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                let value = value
                    .as_str()
                    .ok_or_else(|| field_error(field, "must be a UUID string"))?;
                let bytes = if value.is_empty() {
                    [0; 16]
                } else {
                    *uuid::Uuid::parse_str(value)
                        .map_err(|source| FixedBlobApplyError::InvalidUuid {
                            field: field.name.clone(),
                            source,
                        })?
                        .as_bytes()
                };
                write_strict(blob, offset, &bytes, field)?;
            }
            FIELD_TAG_REFERENCE_RID => {
                let rid = value
                    .as_integer()
                    .and_then(|rid| u64::try_from(rid).ok())
                    .filter(|rid| *rid <= MAX_REFERENCE_RID)
                    .ok_or_else(|| field_error(field, "must be a reference RID between 0 and i64::MAX"))?;
                write_strict(blob, offset, &rid.to_le_bytes(), field)?;
            }
            tag => {
                return Err(FixedBlobApplyError::UnsupportedTypeTag {
                    field: field.name.clone(),
                    tag,
                });
            }
        }
    }
    Ok(())
}

fn strict_number(value: &acacia_binary::Value, field: &FieldEntry) -> Result<f64, FixedBlobApplyError> {
    value
        .as_float()
        .or_else(|| value.as_integer().map(|value| value as f64))
        .ok_or_else(|| field_error(field, "must be numeric"))
}

/// `value` as an f32, or `None` when it is out of range or, unless it is
/// `live`, not finite to begin with.
fn strict_f32(
    value: &acacia_binary::Value,
    field: &FieldEntry,
    live: bool,
) -> Result<Option<f32>, FixedBlobApplyError> {
    let number = strict_number(value, field)?;
    let narrowed = number as f32;
    Ok((narrowed.is_finite() || (live && !number.is_finite())).then_some(narrowed))
}

fn write_strict_vector(
    blob: &mut [u8],
    offset: usize,
    value: &acacia_binary::Value,
    field: &FieldEntry,
    component_count: usize,
    live: bool,
) -> Result<(), FixedBlobApplyError> {
    let values = value
        .as_array()
        .filter(|values| values.len() == component_count)
        .ok_or_else(|| FixedBlobApplyError::VectorLengthMismatch {
            field: field.name.clone(),
            expected: component_count,
        })?;
    let mut encoded = Vec::with_capacity(component_count * 4);
    for value in values {
        let value = strict_f32(value, field, live)?.ok_or_else(|| FixedBlobApplyError::NonFiniteVectorComponent {
            field: field.name.clone(),
        })?;
        encoded.extend_from_slice(&value.to_le_bytes());
    }
    write_strict(blob, offset, &encoded, field)
}

fn write_strict(blob: &mut [u8], offset: usize, bytes: &[u8], field: &FieldEntry) -> Result<(), FixedBlobApplyError> {
    let end = offset
        .checked_add(bytes.len())
        .filter(|end| *end <= blob.len())
        .ok_or_else(|| FixedBlobApplyError::OutOfBounds {
            field: field.name.clone(),
        })?;
    blob[offset..end].copy_from_slice(bytes);
    Ok(())
}

fn field_error(field: &FieldEntry, expected: &'static str) -> FixedBlobApplyError {
    FixedBlobApplyError::InvalidValue {
        field: field.name.clone(),
        expected,
    }
}

fn field_value<'a>(table: &'a acacia_binary::Table, path: &str) -> Option<&'a acacia_binary::Value> {
    if table.contains_key(path) {
        return table.get(path);
    }
    let (head, tail) = path.split_once('.')?;
    field_value(table.get(head)?.as_table()?, tail)
}
