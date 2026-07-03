//! Fixed-layout field blob <-> TOML conversion: each [`FieldEntry`]'s
//! `type_tag` selects a fixed-size little-endian slot in the blob and the
//! matching TOML value type. Out-of-range offsets are skipped.

use super::types::{toml_to_u64, u64_to_toml, FieldEntry, FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF};

/// Serialize a field blob to a TOML table using field metadata.
/// Each field is written as a named TOML key with the appropriate value type.
pub fn blob_to_toml(blob: &[u8], fields: &[FieldEntry]) -> toml::Table {
    let mut table = toml::Table::new();
    for field in fields {
        let offset = field.ecs_offset as usize;
        let value = match field.type_tag {
            0 => {
                // f32
                if offset + 4 <= blob.len() {
                    let v = f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    toml::Value::Float(v as f64)
                } else {
                    continue;
                }
            }
            1 => {
                // i32
                if offset + 4 <= blob.len() {
                    let v = i32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    toml::Value::Integer(v as i64)
                } else {
                    continue;
                }
            }
            2 => {
                // bool (u8)
                if offset < blob.len() {
                    toml::Value::Boolean(blob[offset] != 0)
                } else {
                    continue;
                }
            }
            3 => {
                // f64
                if offset + 8 <= blob.len() {
                    let v = f64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    toml::Value::Float(v)
                } else {
                    continue;
                }
            }
            4 => {
                // i64
                if offset + 8 <= blob.len() {
                    let v = i64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    toml::Value::Integer(v)
                } else {
                    continue;
                }
            }
            5 => {
                // i16
                if offset + 2 <= blob.len() {
                    let v = i16::from_le_bytes(blob[offset..offset + 2].try_into().unwrap());
                    toml::Value::Integer(v as i64)
                } else {
                    continue;
                }
            }
            6 => {
                // u32
                if offset + 4 <= blob.len() {
                    let v = u32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    toml::Value::Integer(v as i64)
                } else {
                    continue;
                }
            }
            7 => {
                // u64
                if offset + 8 <= blob.len() {
                    let v = u64::from_le_bytes(blob[offset..offset + 8].try_into().unwrap());
                    u64_to_toml(v)
                } else {
                    continue;
                }
            }
            8 => {
                // vec2 [f32; 2]
                if offset + 8 <= blob.len() {
                    let x = f32::from_le_bytes(blob[offset..offset + 4].try_into().unwrap());
                    let y = f32::from_le_bytes(blob[offset + 4..offset + 8].try_into().unwrap());
                    toml::Value::Array(vec![
                        toml::Value::Float(x as f64),
                        toml::Value::Float(y as f64),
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
                    toml::Value::Array(vec![
                        toml::Value::Float(x as f64),
                        toml::Value::Float(y as f64),
                        toml::Value::Float(z as f64),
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
                    toml::Value::Array(vec![
                        toml::Value::Float(x as f64),
                        toml::Value::Float(y as f64),
                        toml::Value::Float(z as f64),
                        toml::Value::Float(w as f64),
                    ])
                } else {
                    continue;
                }
            }
            12 => {
                // u8 (byte, distinct from bool)
                if offset < blob.len() {
                    toml::Value::Integer(blob[offset] as i64)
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
                        toml::Value::String(String::new())
                    } else {
                        toml::Value::String(uuid::Uuid::from_bytes(bytes).to_string())
                    }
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

/// Deserialize a TOML table into a field blob using field metadata.
/// Returns a zeroed blob with values populated from matching TOML keys.
/// Missing keys in the TOML table leave those bytes as zero (default).
pub fn toml_to_blob(table: &toml::Table, fields: &[FieldEntry], blob_size: usize) -> Vec<u8> {
    let mut blob = vec![0u8; blob_size];
    for field in fields {
        let value = match table.get(&field.name) {
            Some(v) => v,
            None => continue,
        };
        let offset = field.ecs_offset as usize;
        match field.type_tag {
            0 => {
                // f32
                if let Some(v) = value
                    .as_float()
                    .or_else(|| value.as_integer().map(|i| i as f64))
                {
                    if offset + 4 <= blob.len() {
                        blob[offset..offset + 4].copy_from_slice(&(v as f32).to_le_bytes());
                    }
                }
            }
            1 => {
                // i32
                if let Some(v) = value.as_integer() {
                    if offset + 4 <= blob.len() {
                        blob[offset..offset + 4].copy_from_slice(&(v as i32).to_le_bytes());
                    }
                }
            }
            2 => {
                // bool (u8)
                if let Some(v) = value.as_bool() {
                    if offset < blob.len() {
                        blob[offset] = if v { 1 } else { 0 };
                    }
                }
            }
            3 => {
                // f64
                if let Some(v) = value
                    .as_float()
                    .or_else(|| value.as_integer().map(|i| i as f64))
                {
                    if offset + 8 <= blob.len() {
                        blob[offset..offset + 8].copy_from_slice(&v.to_le_bytes());
                    }
                }
            }
            4 => {
                // i64
                if let Some(v) = value.as_integer() {
                    if offset + 8 <= blob.len() {
                        blob[offset..offset + 8].copy_from_slice(&v.to_le_bytes());
                    }
                }
            }
            5 => {
                // i16
                if let Some(v) = value.as_integer() {
                    if offset + 2 <= blob.len() {
                        blob[offset..offset + 2].copy_from_slice(&(v as i16).to_le_bytes());
                    }
                }
            }
            6 => {
                // u32
                if let Some(v) = value.as_integer() {
                    if offset + 4 <= blob.len() {
                        blob[offset..offset + 4].copy_from_slice(&(v as u32).to_le_bytes());
                    }
                }
            }
            7 => {
                // u64
                if let Some(v) = toml_to_u64(value) {
                    if offset + 8 <= blob.len() {
                        blob[offset..offset + 8].copy_from_slice(&v.to_le_bytes());
                    }
                }
            }
            8 => {
                // vec2 [f32; 2]
                if let Some(arr) = value.as_array() {
                    if arr.len() >= 2 && offset + 8 <= blob.len() {
                        for (i, elem) in arr.iter().take(2).enumerate() {
                            if let Some(v) = elem
                                .as_float()
                                .or_else(|| elem.as_integer().map(|i| i as f64))
                            {
                                let off = offset + i * 4;
                                blob[off..off + 4].copy_from_slice(&(v as f32).to_le_bytes());
                            }
                        }
                    }
                }
            }
            9 => {
                // vec3 [f32; 3]
                if let Some(arr) = value.as_array() {
                    if arr.len() >= 3 && offset + 12 <= blob.len() {
                        for (i, elem) in arr.iter().take(3).enumerate() {
                            if let Some(v) = elem
                                .as_float()
                                .or_else(|| elem.as_integer().map(|i| i as f64))
                            {
                                let off = offset + i * 4;
                                blob[off..off + 4].copy_from_slice(&(v as f32).to_le_bytes());
                            }
                        }
                    }
                }
            }
            10 | 11 => {
                // vec4 / quaternion [f32; 4]
                if let Some(arr) = value.as_array() {
                    if arr.len() >= 4 && offset + 16 <= blob.len() {
                        for (i, elem) in arr.iter().take(4).enumerate() {
                            if let Some(v) = elem
                                .as_float()
                                .or_else(|| elem.as_integer().map(|i| i as f64))
                            {
                                let off = offset + i * 4;
                                blob[off..off + 4].copy_from_slice(&(v as f32).to_le_bytes());
                            }
                        }
                    }
                }
            }
            12 => {
                // u8 (byte)
                if let Some(v) = value.as_integer() {
                    if offset < blob.len() {
                        blob[offset] = v as u8;
                    }
                }
            }
            // Asset refs and node/component refs share the 16-byte UUID layout.
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                if offset + 16 <= blob.len() {
                    if let Some(value) = value.as_str() {
                        if value.is_empty() {
                            continue;
                        }

                        if let Ok(uuid) = uuid::Uuid::parse_str(value) {
                            blob[offset..offset + 16].copy_from_slice(uuid.as_bytes());
                        }
                    }
                }
            }
            _ => {}
        }
    }
    blob
}
