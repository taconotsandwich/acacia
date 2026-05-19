//! Loader for `field_map.bin` -- the binary metadata emitted by the
//! post-build FieldScanner. Each entry describes a script type's ECS-backed
//! serialized field blob layout, which is used at engine startup to register
//! the corresponding `ComponentTypeId` in the ECS.

use std::collections::HashMap;
use std::io::{self, Cursor, Read};
use std::path::Path;

/// One field inside a field blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldEntry {
    /// Type tag (0=f32, 1=i32, 2=bool/u8, 3=f64, 4=i64, 5=i16, 6=u32, 7=u64,
    /// 8=vec2, 9=vec3, 10=vec4, 11=quat, 12=u8, 17=asset ref UUID bytes).
    pub type_tag: u8,
    /// Byte offset of this field within the blob.
    pub ecs_offset: u16,
    /// Original C# field name.
    pub name: String,
}

/// Variable-size serialized field kind.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum DynamicFieldKind {
    Scalar = 0,
    Array = 1,
    List = 2,
    Dictionary = 3,
}

impl DynamicFieldKind {
    fn from_u8(value: u8) -> io::Result<Self> {
        match value {
            0 => Ok(Self::Scalar),
            1 => Ok(Self::Array),
            2 => Ok(Self::List),
            3 => Ok(Self::Dictionary),
            _ => Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("unsupported dynamic field kind: {value}"),
            )),
        }
    }
}

pub const DYNAMIC_TAG_F32: u8 = 0;
pub const DYNAMIC_TAG_I32: u8 = 1;
pub const DYNAMIC_TAG_BOOL: u8 = 2;
pub const DYNAMIC_TAG_F64: u8 = 3;
pub const DYNAMIC_TAG_I64: u8 = 4;
pub const DYNAMIC_TAG_I16: u8 = 5;
pub const DYNAMIC_TAG_U32: u8 = 6;
pub const DYNAMIC_TAG_U64: u8 = 7;
pub const DYNAMIC_TAG_U8: u8 = 12;
pub const DYNAMIC_TAG_STRING: u8 = 13;
pub const DYNAMIC_TAG_I8: u8 = 14;
pub const DYNAMIC_TAG_U16: u8 = 15;
pub const DYNAMIC_TAG_CHAR: u8 = 16;

pub const FIELD_TAG_ASSET_REF: u8 = 17;

const NULL_MARKER_KEY: &str = "__acacia_null";

/// One variable-size field stored in `DynamicScriptFields`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DynamicFieldEntry {
    pub kind: DynamicFieldKind,
    /// Element tag for arrays/lists, otherwise 0.
    pub element_tag: u8,
    /// Key tag for dictionaries, otherwise 0.
    pub key_tag: u8,
    /// Scalar tag for scalar fields, value tag for dictionaries, otherwise 0.
    pub value_tag: u8,
    /// Original C# field name.
    pub name: String,
}

/// Metadata for one script type's field blob.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FieldBlobEntry {
    /// xxHash64 of the fully-qualified type name.
    pub type_id: u64,
    /// Total blob size in bytes (including padding).
    pub blob_size: u32,
    /// Blob alignment in bytes.
    pub blob_alignment: u32,
    /// Per-field metadata.
    pub fields: Vec<FieldEntry>,
    /// Variable-size serialized fields for this script type.
    pub dynamic_fields: Vec<DynamicFieldEntry>,
}

const MAGIC: &[u8; 4] = b"ACSF";
pub const VERSION: u16 = 1;

/// Load `field_map.bin` from the given path.
/// Returns an empty vec if the file does not exist.
pub fn load_field_map(path: &Path) -> io::Result<Vec<FieldBlobEntry>> {
    if !path.exists() {
        return Ok(Vec::new());
    }

    let data = std::fs::read(path)?;
    parse_field_map(&data)
}

/// Parse a `field_map.bin` from a byte slice.
pub fn parse_field_map(data: &[u8]) -> io::Result<Vec<FieldBlobEntry>> {
    let mut cursor = io::Cursor::new(data);

    let mut magic = [0u8; 4];
    cursor.read_exact(&mut magic)?;
    if &magic != MAGIC {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "bad field_map magic",
        ));
    }

    let version = read_u16_le(&mut cursor)?;
    if version != VERSION {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("unsupported field_map version: {version}"),
        ));
    }

    let entry_count = read_u16_le(&mut cursor)? as usize;
    let mut entries = Vec::with_capacity(entry_count);

    for _ in 0..entry_count {
        let type_id = read_u64_le(&mut cursor)?;
        let blob_size = read_u32_le(&mut cursor)?;
        let blob_alignment = read_u32_le(&mut cursor)?;
        let field_count = read_u16_le(&mut cursor)? as usize;

        let mut fields = Vec::with_capacity(field_count);
        for _ in 0..field_count {
            let mut tag = [0u8; 1];
            cursor.read_exact(&mut tag)?;
            let type_tag = tag[0];

            let ecs_offset = read_u16_le(&mut cursor)?;

            let name_len = read_u16_le(&mut cursor)? as usize;
            let mut name_bytes = vec![0u8; name_len];
            cursor.read_exact(&mut name_bytes)?;
            let name = String::from_utf8(name_bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

            fields.push(FieldEntry {
                type_tag,
                ecs_offset,
                name,
            });
        }

        let dynamic_count = read_u16_le(&mut cursor)? as usize;

        let mut dynamic_fields = Vec::with_capacity(dynamic_count);
        for _ in 0..dynamic_count {
            let mut kind = [0u8; 1];
            cursor.read_exact(&mut kind)?;
            let kind = DynamicFieldKind::from_u8(kind[0])?;

            let mut tags = [0u8; 3];
            cursor.read_exact(&mut tags)?;

            let name_len = read_u16_le(&mut cursor)? as usize;
            let mut name_bytes = vec![0u8; name_len];
            cursor.read_exact(&mut name_bytes)?;
            let name = String::from_utf8(name_bytes)
                .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;

            dynamic_fields.push(DynamicFieldEntry {
                kind,
                element_tag: tags[0],
                key_tag: tags[1],
                value_tag: tags[2],
                name,
            });
        }

        entries.push(FieldBlobEntry {
            type_id,
            blob_size,
            blob_alignment,
            fields,
            dynamic_fields,
        });
    }

    Ok(entries)
}

fn read_u16_le(r: &mut impl Read) -> io::Result<u16> {
    let mut buf = [0u8; 2];
    r.read_exact(&mut buf)?;
    Ok(u16::from_le_bytes(buf))
}

fn read_u32_le(r: &mut impl Read) -> io::Result<u32> {
    let mut buf = [0u8; 4];
    r.read_exact(&mut buf)?;
    Ok(u32::from_le_bytes(buf))
}

fn read_u64_le(r: &mut impl Read) -> io::Result<u64> {
    let mut buf = [0u8; 8];
    r.read_exact(&mut buf)?;
    Ok(u64::from_le_bytes(buf))
}

fn u64_to_toml(value: u64) -> toml::Value {
    match i64::try_from(value) {
        Ok(value) => toml::Value::Integer(value),
        Err(_) => toml::Value::String(value.to_string()),
    }
}

fn toml_to_u64(value: &toml::Value) -> Option<u64> {
    if let Some(value) = value.as_integer() {
        return u64::try_from(value).ok();
    }
    value.as_str()?.parse::<u64>().ok()
}

fn null_toml_value() -> toml::Value {
    let mut table = toml::Table::new();
    table.insert(NULL_MARKER_KEY.to_owned(), toml::Value::Boolean(true));
    toml::Value::Table(table)
}

fn is_null_toml_value(value: &toml::Value) -> bool {
    value
        .as_table()
        .and_then(|table| table.get(NULL_MARKER_KEY))
        .and_then(toml::Value::as_bool)
        .unwrap_or(false)
}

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
            FIELD_TAG_ASSET_REF => {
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
            FIELD_TAG_ASSET_REF => {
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
                    return Some(bytes);
                }
            }

            let arr = value.as_array()?;
            write_i32(&mut bytes, i32::try_from(arr.len()).ok()?);
            for pair in arr {
                let pair = pair.as_array()?;
                if pair.len() < 2 {
                    return None;
                }
                write_dynamic_scalar(&mut bytes, field.key_tag, &pair[0])?;
                write_dynamic_scalar(&mut bytes, field.value_tag, &pair[1])?;
            }
        }
    }
    Some(bytes)
}

/// Convert generated binary dynamic-field data into a TOML field value.
pub fn dynamic_binary_to_toml(bytes: &[u8], field: &DynamicFieldEntry) -> Option<toml::Value> {
    let mut cursor = Cursor::new(bytes);
    match field.kind {
        DynamicFieldKind::Scalar => read_dynamic_scalar(&mut cursor, field.value_tag),
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            let count = read_i32(&mut cursor)?;
            if count < 0 {
                return Some(null_toml_value());
            }
            let mut values = Vec::with_capacity(count as usize);
            for _ in 0..count {
                values.push(read_dynamic_scalar(&mut cursor, field.element_tag)?);
            }
            Some(toml::Value::Array(values))
        }
        DynamicFieldKind::Dictionary => {
            let count = read_i32(&mut cursor)?;
            if count < 0 {
                return Some(null_toml_value());
            }

            if field.key_tag == DYNAMIC_TAG_STRING {
                let mut table = toml::Table::new();
                for _ in 0..count {
                    let key = read_dynamic_string(&mut cursor)?;
                    let value = read_dynamic_scalar(&mut cursor, field.value_tag)?;
                    table.insert(key, value);
                }
                return Some(toml::Value::Table(table));
            }

            let mut pairs = Vec::with_capacity(count as usize);
            for _ in 0..count {
                let key = read_dynamic_scalar(&mut cursor, field.key_tag)?;
                let value = read_dynamic_scalar(&mut cursor, field.value_tag)?;
                pairs.push(toml::Value::Array(vec![key, value]));
            }
            Some(toml::Value::Array(pairs))
        }
    }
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
            let ch = value.as_str()?.chars().next()?;
            let v = u16::try_from(ch as u32).ok()?;
            out.extend_from_slice(&v.to_le_bytes());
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
        _ => None,
    }
}

fn write_dynamic_string(out: &mut Vec<u8>, value: &str) {
    let bytes = value.as_bytes();
    write_i32(out, i32::try_from(bytes.len()).unwrap_or(i32::MAX));
    out.extend_from_slice(bytes);
}

fn read_dynamic_string(cursor: &mut Cursor<&[u8]>) -> Option<String> {
    let len = read_i32(cursor)?;
    if len < 0 {
        return Some(String::new());
    }
    let len = len as usize;
    let pos = cursor.position() as usize;
    let data = cursor.get_ref();
    if pos.checked_add(len)? > data.len() {
        return None;
    }
    let bytes = data[pos..pos + len].to_vec();
    cursor.set_position((pos + len) as u64);
    String::from_utf8(bytes).ok()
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

fn write_i32(out: &mut Vec<u8>, value: i32) {
    out.extend_from_slice(&value.to_le_bytes());
}

fn read_exact<const N: usize>(cursor: &mut Cursor<&[u8]>) -> Option<[u8; N]> {
    let pos = cursor.position() as usize;
    let data = cursor.get_ref();
    if pos.checked_add(N)? > data.len() {
        return None;
    }
    let mut bytes = [0u8; N];
    bytes.copy_from_slice(&data[pos..pos + N]);
    cursor.set_position((pos + N) as u64);
    Some(bytes)
}

fn read_u8(cursor: &mut Cursor<&[u8]>) -> Option<u8> {
    Some(read_exact::<1>(cursor)?[0])
}

fn read_i8(cursor: &mut Cursor<&[u8]>) -> Option<i8> {
    Some(read_u8(cursor)? as i8)
}

fn read_u16(cursor: &mut Cursor<&[u8]>) -> Option<u16> {
    Some(u16::from_le_bytes(read_exact::<2>(cursor)?))
}

fn read_i16(cursor: &mut Cursor<&[u8]>) -> Option<i16> {
    Some(i16::from_le_bytes(read_exact::<2>(cursor)?))
}

fn read_i32(cursor: &mut Cursor<&[u8]>) -> Option<i32> {
    Some(i32::from_le_bytes(read_exact::<4>(cursor)?))
}

fn read_u32(cursor: &mut Cursor<&[u8]>) -> Option<u32> {
    Some(u32::from_le_bytes(read_exact::<4>(cursor)?))
}

fn read_i64(cursor: &mut Cursor<&[u8]>) -> Option<i64> {
    Some(i64::from_le_bytes(read_exact::<8>(cursor)?))
}

fn read_u64(cursor: &mut Cursor<&[u8]>) -> Option<u64> {
    Some(u64::from_le_bytes(read_exact::<8>(cursor)?))
}

fn read_f32(cursor: &mut Cursor<&[u8]>) -> Option<f32> {
    Some(f32::from_le_bytes(read_exact::<4>(cursor)?))
}

fn read_f64(cursor: &mut Cursor<&[u8]>) -> Option<f64> {
    Some(f64::from_le_bytes(read_exact::<8>(cursor)?))
}

/// World resource storing loaded field map data for all registered script types.
///
/// Populated during engine init by loading `field_map.bin`. Used by the script
/// attach logic to convert `PendingScriptFields` TOML data into field blobs.
pub struct FieldMapResource {
    /// Maps script type ID (xxHash64) to field blob entry.
    entries: HashMap<u64, FieldBlobEntry>,
    /// Maps script type name to type ID for name-based lookup.
    name_to_id: HashMap<String, u64>,
}

impl FieldMapResource {
    /// Create an empty resource.
    pub fn new() -> Self {
        Self {
            entries: HashMap::new(),
            name_to_id: HashMap::new(),
        }
    }

    /// Create from a loaded field map.
    pub fn from_entries(entries: Vec<FieldBlobEntry>) -> Self {
        let mut res = Self::new();
        for entry in entries {
            res.entries.insert(entry.type_id, entry);
        }
        res
    }

    /// Register a name -> type_id mapping. Called after script type registration
    /// so we can look up field entries by script name (as found in .acacia files).
    pub fn register_name(&mut self, name: String, type_id: u64) {
        self.name_to_id.insert(name, type_id);
    }

    /// Look up field blob entry by type ID.
    pub fn get_by_id(&self, type_id: u64) -> Option<&FieldBlobEntry> {
        self.entries.get(&type_id)
    }

    /// Look up field blob entry by script type name.
    pub fn get_by_name(&self, name: &str) -> Option<&FieldBlobEntry> {
        self.name_to_id
            .get(name)
            .and_then(|id| self.entries.get(id))
    }
}

impl Default for FieldMapResource {
    fn default() -> Self {
        Self::new()
    }
}

impl acacia_ecs::resource::Resource for FieldMapResource {}

#[cfg(test)]
mod tests {
    use super::*;

    fn build_field_map_bin(entries: &[FieldBlobEntry]) -> Vec<u8> {
        let mut data = Vec::new();
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&VERSION.to_le_bytes());
        data.extend_from_slice(&(entries.len() as u16).to_le_bytes());

        for entry in entries {
            data.extend_from_slice(&entry.type_id.to_le_bytes());
            data.extend_from_slice(&entry.blob_size.to_le_bytes());
            data.extend_from_slice(&entry.blob_alignment.to_le_bytes());
            data.extend_from_slice(&(entry.fields.len() as u16).to_le_bytes());

            for field in &entry.fields {
                data.push(field.type_tag);
                data.extend_from_slice(&field.ecs_offset.to_le_bytes());
                let name_bytes = field.name.as_bytes();
                data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
                data.extend_from_slice(name_bytes);
            }

            data.extend_from_slice(&(entry.dynamic_fields.len() as u16).to_le_bytes());
            for field in &entry.dynamic_fields {
                data.push(field.kind as u8);
                data.push(field.element_tag);
                data.push(field.key_tag);
                data.push(field.value_tag);
                let name_bytes = field.name.as_bytes();
                data.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
                data.extend_from_slice(name_bytes);
            }
        }

        data
    }

    #[test]
    fn parse_empty_field_map() {
        let data = build_field_map_bin(&[]);
        let entries = parse_field_map(&data).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn parse_single_entry() {
        let entry = FieldBlobEntry {
            type_id: 0xDEADBEEF,
            blob_size: 8,
            blob_alignment: 4,
            fields: vec![
                FieldEntry {
                    type_tag: 0,
                    ecs_offset: 0,
                    name: "Speed".to_owned(),
                },
                FieldEntry {
                    type_tag: 1,
                    ecs_offset: 4,
                    name: "Health".to_owned(),
                },
            ],
            dynamic_fields: Vec::new(),
        };
        let data = build_field_map_bin(std::slice::from_ref(&entry));
        let parsed = parse_field_map(&data).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], entry);
    }

    #[test]
    fn parse_dynamic_fields() {
        let entry = FieldBlobEntry {
            type_id: 0xD1A,
            blob_size: 0,
            blob_alignment: 1,
            fields: Vec::new(),
            dynamic_fields: vec![
                DynamicFieldEntry {
                    kind: DynamicFieldKind::Scalar,
                    element_tag: 0,
                    key_tag: 0,
                    value_tag: DYNAMIC_TAG_STRING,
                    name: "Label".to_owned(),
                },
                DynamicFieldEntry {
                    kind: DynamicFieldKind::List,
                    element_tag: DYNAMIC_TAG_I32,
                    key_tag: 0,
                    value_tag: 0,
                    name: "Scores".to_owned(),
                },
            ],
        };
        let data = build_field_map_bin(std::slice::from_ref(&entry));
        let parsed = parse_field_map(&data).unwrap();
        assert_eq!(parsed, vec![entry]);
    }

    #[test]
    fn parse_multiple_entries() {
        let entries = vec![
            FieldBlobEntry {
                type_id: 1,
                blob_size: 4,
                blob_alignment: 4,
                fields: vec![FieldEntry {
                    type_tag: 0,
                    ecs_offset: 0,
                    name: "Value".to_owned(),
                }],
                dynamic_fields: Vec::new(),
            },
            FieldBlobEntry {
                type_id: 2,
                blob_size: 16,
                blob_alignment: 8,
                fields: vec![FieldEntry {
                    type_tag: 3,
                    ecs_offset: 0,
                    name: "Position".to_owned(),
                }],
                dynamic_fields: Vec::new(),
            },
        ];
        let data = build_field_map_bin(&entries);
        let parsed = parse_field_map(&data).unwrap();
        assert_eq!(parsed, entries);
    }

    #[test]
    fn bad_magic_returns_error() {
        let data = b"XXXX\x01\x00\x00\x00";
        let result = parse_field_map(data);
        assert!(result.is_err());
    }

    #[test]
    fn unsupported_version_returns_error() {
        let mut data = Vec::new();
        data.extend_from_slice(MAGIC);
        data.extend_from_slice(&99u16.to_le_bytes());
        data.extend_from_slice(&0u16.to_le_bytes());
        let result = parse_field_map(&data);
        assert!(result.is_err());
    }

    #[test]
    fn load_missing_file_returns_empty() {
        let path = Path::new("/tmp/nonexistent_field_map.bin");
        let entries = load_field_map(path).unwrap();
        assert!(entries.is_empty());
    }

    #[test]
    fn blob_to_toml_basic_types() {
        let fields = vec![
            FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_owned(),
            },
            FieldEntry {
                type_tag: 1,
                ecs_offset: 4,
                name: "Health".to_owned(),
            },
        ];
        let mut blob = vec![0u8; 8];
        blob[0..4].copy_from_slice(&5.0f32.to_le_bytes());
        blob[4..8].copy_from_slice(&100i32.to_le_bytes());

        let table = blob_to_toml(&blob, &fields);
        assert_eq!(table.get("Speed").unwrap().as_float().unwrap(), 5.0);
        assert_eq!(table.get("Health").unwrap().as_integer().unwrap(), 100);
    }

    #[test]
    fn blob_to_toml_bool_field() {
        let fields = vec![FieldEntry {
            type_tag: 2,
            ecs_offset: 0,
            name: "Active".to_owned(),
        }];
        let blob = vec![1u8];
        let table = blob_to_toml(&blob, &fields);
        assert!(table.get("Active").unwrap().as_bool().unwrap());
    }

    #[test]
    fn blob_to_toml_vec3_field() {
        let fields = vec![FieldEntry {
            type_tag: 9,
            ecs_offset: 0,
            name: "Position".to_owned(),
        }];
        let mut blob = vec![0u8; 12];
        blob[0..4].copy_from_slice(&1.0f32.to_le_bytes());
        blob[4..8].copy_from_slice(&2.0f32.to_le_bytes());
        blob[8..12].copy_from_slice(&3.0f32.to_le_bytes());

        let table = blob_to_toml(&blob, &fields);
        let arr = table.get("Position").unwrap().as_array().unwrap();
        assert_eq!(arr.len(), 3);
        assert_eq!(arr[0].as_float().unwrap(), 1.0);
        assert_eq!(arr[1].as_float().unwrap(), 2.0);
        assert_eq!(arr[2].as_float().unwrap(), 3.0);
    }

    #[test]
    fn toml_to_blob_basic_types() {
        let fields = vec![
            FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_owned(),
            },
            FieldEntry {
                type_tag: 1,
                ecs_offset: 4,
                name: "Health".to_owned(),
            },
        ];
        let mut table = toml::Table::new();
        table.insert("Speed".to_owned(), toml::Value::Float(5.0));
        table.insert("Health".to_owned(), toml::Value::Integer(100));

        let blob = toml_to_blob(&table, &fields, 8);
        let speed = f32::from_le_bytes(blob[0..4].try_into().unwrap());
        let health = i32::from_le_bytes(blob[4..8].try_into().unwrap());
        assert_eq!(speed, 5.0);
        assert_eq!(health, 100);
    }

    #[test]
    fn toml_to_blob_missing_key_stays_zero() {
        let fields = vec![
            FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_owned(),
            },
            FieldEntry {
                type_tag: 1,
                ecs_offset: 4,
                name: "Health".to_owned(),
            },
        ];
        let mut table = toml::Table::new();
        table.insert("Speed".to_owned(), toml::Value::Float(3.0));

        let blob = toml_to_blob(&table, &fields, 8);
        let speed = f32::from_le_bytes(blob[0..4].try_into().unwrap());
        let health = i32::from_le_bytes(blob[4..8].try_into().unwrap());
        assert_eq!(speed, 3.0);
        assert_eq!(health, 0);
    }

    #[test]
    fn asset_ref_blob_toml_round_trip() {
        let fields = vec![FieldEntry {
            type_tag: FIELD_TAG_ASSET_REF,
            ecs_offset: 0,
            name: "Prefab".to_owned(),
        }];
        let asset_id = uuid::Uuid::parse_str("6f9619ff-8b86-d011-b42d-00cf4fc964ff").unwrap();
        let mut original = vec![0u8; 16];
        original.copy_from_slice(asset_id.as_bytes());

        let table = blob_to_toml(&original, &fields);
        assert_eq!(
            table.get("Prefab").and_then(toml::Value::as_str),
            Some("6f9619ff-8b86-d011-b42d-00cf4fc964ff")
        );

        let restored = toml_to_blob(&table, &fields, 16);
        assert_eq!(restored, original);
    }

    #[test]
    fn empty_asset_ref_blob_serializes_as_empty_string() {
        let fields = vec![FieldEntry {
            type_tag: FIELD_TAG_ASSET_REF,
            ecs_offset: 0,
            name: "Prefab".to_owned(),
        }];

        let table = blob_to_toml(&[0u8; 16], &fields);
        assert_eq!(table.get("Prefab").and_then(toml::Value::as_str), Some(""));

        let restored = toml_to_blob(&table, &fields, 16);
        assert_eq!(restored, vec![0u8; 16]);
    }

    #[test]
    fn blob_toml_round_trip() {
        let fields = vec![
            FieldEntry {
                type_tag: 0,
                ecs_offset: 0,
                name: "Speed".to_owned(),
            },
            FieldEntry {
                type_tag: 1,
                ecs_offset: 4,
                name: "Health".to_owned(),
            },
            FieldEntry {
                type_tag: 2,
                ecs_offset: 8,
                name: "Active".to_owned(),
            },
        ];
        let mut original = vec![0u8; 12];
        original[0..4].copy_from_slice(&7.5f32.to_le_bytes());
        original[4..8].copy_from_slice(&42i32.to_le_bytes());
        original[8] = 1;

        let table = blob_to_toml(&original, &fields);
        let restored = toml_to_blob(&table, &fields, 12);

        assert_eq!(original[0..9], restored[0..9]);
    }

    #[test]
    fn u64_values_above_i64_max_round_trip_as_toml_strings() {
        let fields = vec![FieldEntry {
            type_tag: 7,
            ecs_offset: 0,
            name: "Mask".to_owned(),
        }];
        let original_value = i64::MAX as u64 + 42;
        let mut original = vec![0u8; 8];
        original.copy_from_slice(&original_value.to_le_bytes());

        let table = blob_to_toml(&original, &fields);
        let expected = original_value.to_string();
        assert_eq!(
            table.get("Mask").and_then(toml::Value::as_str),
            Some(expected.as_str())
        );

        let restored = toml_to_blob(&table, &fields, 8);
        assert_eq!(
            u64::from_le_bytes(restored[0..8].try_into().unwrap()),
            original_value
        );
    }

    #[test]
    fn dynamic_binary_toml_round_trip() {
        let field = DynamicFieldEntry {
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_STRING,
            key_tag: 0,
            value_tag: 0,
            name: "Tags".to_owned(),
        };
        let value = toml::Value::Array(vec![
            toml::Value::String("alpha".to_owned()),
            toml::Value::String("beta".to_owned()),
        ]);

        let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
        let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();

        assert_eq!(restored, value);
    }

    #[test]
    fn dynamic_null_round_trip_uses_explicit_marker() {
        let field = DynamicFieldEntry {
            kind: DynamicFieldKind::List,
            element_tag: DYNAMIC_TAG_STRING,
            key_tag: 0,
            value_tag: 0,
            name: "Tags".to_owned(),
        };
        let value = null_toml_value();

        let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
        let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();

        assert!(is_null_toml_value(&restored));
    }

    #[test]
    fn dynamic_u64_values_above_i64_max_round_trip_as_toml_strings() {
        let field = DynamicFieldEntry {
            kind: DynamicFieldKind::Scalar,
            element_tag: 0,
            key_tag: 0,
            value_tag: DYNAMIC_TAG_U64,
            name: "Mask".to_owned(),
        };
        let original_value = i64::MAX as u64 + 42;
        let value = toml::Value::String(original_value.to_string());

        let bytes = dynamic_toml_to_binary(&value, &field).unwrap();
        let restored = dynamic_binary_to_toml(&bytes, &field).unwrap();
        let expected = original_value.to_string();

        assert_eq!(restored.as_str(), Some(expected.as_str()));
    }

    #[test]
    fn round_trip_via_file() {
        let dir = std::env::temp_dir().join("acacia_field_map_test");
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("field_map.bin");

        let entry = FieldBlobEntry {
            type_id: 42,
            blob_size: 4,
            blob_alignment: 4,
            fields: vec![FieldEntry {
                type_tag: 1,
                ecs_offset: 0,
                name: "Score".to_owned(),
            }],
            dynamic_fields: Vec::new(),
        };
        let data = build_field_map_bin(std::slice::from_ref(&entry));
        std::fs::write(&path, &data).unwrap();

        let parsed = load_field_map(&path).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0], entry);

        let _ = std::fs::remove_dir_all(&dir);
    }
}
