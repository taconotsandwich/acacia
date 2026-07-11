//! `field_map.bin` container: the versioned header (`ACSF` magic + version)
//! and the per-type blob table that the post-build FieldScanner emits. Parsing
//! yields the [`FieldBlobEntry`] list registered at engine startup.

use std::collections::HashSet;
use std::io::{self, Read};
use std::path::Path;

use serde_json::Value as JsonValue;

use super::dynamic_field::{
    dictionary_row, dynamic_toml_to_binary, null_toml_value, validate_dynamic_field_payload,
};
use super::types::{
    AggregateLeaf, DynamicFieldDefault, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
    FieldEntry, DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32,
    DYNAMIC_TAG_F64, DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_I8,
    DYNAMIC_TAG_QUATERNION, DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64,
    DYNAMIC_TAG_U8, DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4,
    FIELD_TAG_ASSET_REF, FIELD_TAG_NODE_REF, VERSION,
};

pub(crate) const MAGIC: &[u8; 4] = b"ACSF";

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

            let element_layout = read_aggregate_layout(&mut cursor)?;
            let key_layout = read_aggregate_layout(&mut cursor)?;
            let value_layout = read_aggregate_layout(&mut cursor)?;

            let field = DynamicFieldEntry {
                kind,
                element_tag: tags[0],
                key_tag: tags[1],
                value_tag: tags[2],
                name,
                element_layout,
                key_layout,
                value_layout,
            };
            validate_dynamic_field_tags(&field)?;
            dynamic_fields.push(field);
        }

        let defaults_len = read_u32_le(&mut cursor)? as usize;
        let mut defaults_bytes = vec![0u8; defaults_len];
        cursor.read_exact(&mut defaults_bytes)?;
        let defaults = serde_json::from_slice::<JsonValue>(&defaults_bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        let defaults = defaults.as_object().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "field-map declaration defaults must be a JSON object",
            )
        })?;

        let default_blob = encode_fixed_defaults(defaults, &fields, blob_size as usize)?;

        let mut dynamic_defaults = Vec::with_capacity(dynamic_fields.len());
        for field in &dynamic_fields {
            let value = defaults.get(&field.name).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "missing declaration default for dynamic field {}",
                        field.name
                    ),
                )
            })?;
            if !has_native_declaration_default(field) {
                continue;
            }
            let toml_value = dynamic_default_to_toml(value, field)?;
            let bytes = dynamic_toml_to_binary(&toml_value, field).ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "invalid declaration default for dynamic field {}",
                        field.name
                    ),
                )
            })?;
            if !validate_dynamic_field_payload(&bytes, field) {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "declaration default for dynamic field {} violates its wire layout",
                        field.name
                    ),
                ));
            }
            dynamic_defaults.push(DynamicFieldDefault {
                name: field.name.clone(),
                bytes,
            });
        }

        entries.push(FieldBlobEntry {
            type_id,
            blob_size,
            blob_alignment,
            fields,
            dynamic_fields,
            default_blob,
            dynamic_defaults,
        });
    }

    if cursor.position() as usize != data.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "field_map contains trailing bytes",
        ));
    }
    Ok(entries)
}

fn validate_dynamic_field_tags(field: &DynamicFieldEntry) -> io::Result<()> {
    let invalid = |reason: String| {
        io::Error::new(
            io::ErrorKind::InvalidData,
            format!("dynamic field {} {reason}", field.name),
        )
    };
    let require_supported = |tag: u8, layout: &[AggregateLeaf], role: &str| {
        validate_dynamic_role(tag, layout)
            .map_err(|reason| invalid(format!("uses invalid {role} role: {reason}")))
    };
    let require_unused = |tag: u8, layout: &[AggregateLeaf], role: &str| {
        (tag == 0 && layout.is_empty())
            .then_some(())
            .ok_or_else(|| {
                invalid(format!(
                    "must set unused {role} tag to 0 and its layout empty, found tag {tag} with {} leaves",
                    layout.len()
                ))
            })
    };

    match field.kind {
        DynamicFieldKind::Scalar => {
            require_unused(field.element_tag, &field.element_layout, "element")?;
            require_unused(field.key_tag, &field.key_layout, "key")?;
            require_supported(field.value_tag, &field.value_layout, "value")?;
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            require_supported(field.element_tag, &field.element_layout, "element")?;
            require_unused(field.key_tag, &field.key_layout, "key")?;
            require_unused(field.value_tag, &field.value_layout, "value")?;
        }
        DynamicFieldKind::Dictionary => {
            require_unused(field.element_tag, &field.element_layout, "element")?;
            if !is_supported_dictionary_key_tag(field.key_tag, &field.key_layout) {
                return Err(invalid(format!(
                    "uses unsupported dictionary key tag {}",
                    field.key_tag
                )));
            }
            require_supported(field.key_tag, &field.key_layout, "key")?;
            require_supported(field.value_tag, &field.value_layout, "value")?;
        }
        DynamicFieldKind::Set => {
            require_supported(field.element_tag, &field.element_layout, "element")?;
            require_unused(field.key_tag, &field.key_layout, "key")?;
            require_unused(field.value_tag, &field.value_layout, "value")?;
        }
    }
    Ok(())
}

fn is_supported_dynamic_scalar_tag(tag: u8) -> bool {
    matches!(
        tag,
        DYNAMIC_TAG_F32
            | DYNAMIC_TAG_I32
            | DYNAMIC_TAG_BOOL
            | DYNAMIC_TAG_F64
            | DYNAMIC_TAG_I64
            | DYNAMIC_TAG_I16
            | DYNAMIC_TAG_U32
            | DYNAMIC_TAG_U64
            | DYNAMIC_TAG_VECTOR2
            | DYNAMIC_TAG_VECTOR3
            | DYNAMIC_TAG_VECTOR4
            | DYNAMIC_TAG_QUATERNION
            | DYNAMIC_TAG_U8
            | DYNAMIC_TAG_STRING
            | DYNAMIC_TAG_I8
            | DYNAMIC_TAG_U16
            | DYNAMIC_TAG_CHAR
            | FIELD_TAG_ASSET_REF
            | FIELD_TAG_NODE_REF
    )
}

fn is_supported_dictionary_key_tag(tag: u8, layout: &[AggregateLeaf]) -> bool {
    (tag == DYNAMIC_TAG_AGGREGATE && !layout.is_empty())
        || (is_supported_dynamic_scalar_tag(tag)
            && !matches!(tag, FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF))
}

fn validate_dynamic_role(tag: u8, layout: &[AggregateLeaf]) -> Result<(), String> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        if layout.is_empty() {
            return Err("aggregate tag 19 requires a nonempty layout".to_owned());
        }
        return validate_aggregate_layout(layout);
    }
    if !layout.is_empty() {
        return Err(format!("non-aggregate tag {tag} requires an empty layout"));
    }
    is_supported_dynamic_scalar_tag(tag)
        .then_some(())
        .ok_or_else(|| format!("unsupported tag {tag}"))
}

fn validate_aggregate_layout(layout: &[AggregateLeaf]) -> Result<(), String> {
    let mut paths = HashSet::with_capacity(layout.len());
    for leaf in layout {
        if !is_valid_dotted_path(&leaf.path) {
            return Err(format!("has invalid leaf path {:?}", leaf.path));
        }
        if !paths.insert(leaf.path.as_str()) {
            return Err(format!("has duplicate leaf path {:?}", leaf.path));
        }
        if !is_supported_dynamic_scalar_tag(leaf.tag) {
            return Err(format!(
                "leaf {} uses unsupported scalar tag {}",
                leaf.path, leaf.tag
            ));
        }
    }
    for path in &paths {
        let prefix = format!("{path}.");
        if paths.iter().any(|candidate| candidate.starts_with(&prefix)) {
            return Err(format!("leaf path {path:?} conflicts with a nested leaf"));
        }
    }
    Ok(())
}

fn is_valid_dotted_path(path: &str) -> bool {
    !path.is_empty() && path.split('.').all(|segment| !segment.is_empty())
}

fn has_native_declaration_default(field: &DynamicFieldEntry) -> bool {
    match field.kind {
        DynamicFieldKind::Scalar => {
            matches!(field.value_tag, DYNAMIC_TAG_STRING | DYNAMIC_TAG_AGGREGATE)
        }
        DynamicFieldKind::Array
        | DynamicFieldKind::List
        | DynamicFieldKind::Dictionary
        | DynamicFieldKind::Set => true,
    }
}

fn encode_fixed_defaults(
    defaults: &serde_json::Map<String, JsonValue>,
    fields: &[FieldEntry],
    blob_size: usize,
) -> io::Result<Vec<u8>> {
    let mut blob = vec![0u8; blob_size];
    for field in fields {
        let value = defaults.get(&field.name).ok_or_else(|| {
            invalid_default(field, "is missing from the declaration-default object")
        })?;
        let offset = field.ecs_offset as usize;
        match field.type_tag {
            0 => {
                let value = json_f64(value, field)?;
                let value = value as f32;
                if !value.is_finite() {
                    return Err(invalid_default(field, "is outside the finite f32 range"));
                }
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            1 => {
                let value = value
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be an i32"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            2 => {
                let value = value
                    .as_bool()
                    .ok_or_else(|| invalid_default(field, "must be a boolean"))?;
                write_fixed(&mut blob, offset, &[u8::from(value)], field)?;
            }
            3 => {
                let value = json_f64(value, field)?;
                if !value.is_finite() {
                    return Err(invalid_default(field, "must be a finite f64"));
                }
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            4 => {
                let value = value
                    .as_i64()
                    .ok_or_else(|| invalid_default(field, "must be an i64"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            5 => {
                let value = value
                    .as_i64()
                    .and_then(|value| i16::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be an i16"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            6 => {
                let value = value
                    .as_u64()
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be a u32"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            7 => {
                let value = value
                    .as_u64()
                    .ok_or_else(|| invalid_default(field, "must be a u64"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            8 => encode_float_vector(value, field, 2, &mut blob, offset)?,
            9 => encode_float_vector(value, field, 3, &mut blob, offset)?,
            10 | 11 => encode_float_vector(value, field, 4, &mut blob, offset)?,
            12 => {
                let value = value
                    .as_u64()
                    .and_then(|value| u8::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be a u8"))?;
                write_fixed(&mut blob, offset, &[value], field)?;
            }
            DYNAMIC_TAG_I8 => {
                let value = value
                    .as_i64()
                    .and_then(|value| i8::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be an i8"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => {
                let value = value
                    .as_u64()
                    .and_then(|value| u16::try_from(value).ok())
                    .ok_or_else(|| invalid_default(field, "must be a u16"))?;
                write_fixed(&mut blob, offset, &value.to_le_bytes(), field)?;
            }
            FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
                if value.is_null() {
                    write_fixed(&mut blob, offset, &[0; 16], field)?;
                } else {
                    let text = value
                        .as_str()
                        .ok_or_else(|| invalid_default(field, "must be null or a UUID string"))?;
                    if text.is_empty() {
                        write_fixed(&mut blob, offset, &[0; 16], field)?;
                    } else {
                        let uuid = uuid::Uuid::parse_str(text)
                            .map_err(|_| invalid_default(field, "contains an invalid UUID"))?;
                        write_fixed(&mut blob, offset, uuid.as_bytes(), field)?;
                    }
                }
            }
            tag => {
                return Err(invalid_default(
                    field,
                    &format!("uses unsupported fixed type tag {tag}"),
                ));
            }
        }
    }
    Ok(blob)
}

fn encode_float_vector(
    value: &JsonValue,
    field: &FieldEntry,
    component_count: usize,
    blob: &mut [u8],
    offset: usize,
) -> io::Result<()> {
    let values = value
        .as_array()
        .filter(|values| values.len() == component_count)
        .ok_or_else(|| {
            invalid_default(
                field,
                &format!("must be an array of exactly {component_count} numbers"),
            )
        })?;
    let mut encoded = Vec::with_capacity(component_count * 4);
    for value in values {
        let value = json_f64(value, field)? as f32;
        if !value.is_finite() {
            return Err(invalid_default(
                field,
                "contains a component outside the finite f32 range",
            ));
        }
        encoded.extend_from_slice(&value.to_le_bytes());
    }
    write_fixed(blob, offset, &encoded, field)
}

fn json_f64(value: &JsonValue, field: &FieldEntry) -> io::Result<f64> {
    value
        .as_f64()
        .ok_or_else(|| invalid_default(field, "must be a JSON number"))
}

fn write_fixed(blob: &mut [u8], offset: usize, bytes: &[u8], field: &FieldEntry) -> io::Result<()> {
    let end = offset
        .checked_add(bytes.len())
        .filter(|end| *end <= blob.len())
        .ok_or_else(|| invalid_default(field, "does not fit in the declared fixed blob layout"))?;
    blob[offset..end].copy_from_slice(bytes);
    Ok(())
}

fn invalid_default(field: &FieldEntry, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "declaration default for fixed field {} {reason}",
            field.name
        ),
    )
}

fn dynamic_default_to_toml(
    value: &JsonValue,
    field: &DynamicFieldEntry,
) -> io::Result<toml::Value> {
    if value.is_null() {
        return Ok(null_toml_value());
    }

    match field.kind {
        DynamicFieldKind::Scalar => json_role_to_toml(value, field.value_tag, &field.value_layout),
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            let values = value.as_array().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "declaration default for {} must be an array or null",
                        field.name
                    ),
                )
            })?;
            values
                .iter()
                .map(|value| json_role_to_toml(value, field.element_tag, &field.element_layout))
                .collect::<io::Result<Vec<_>>>()
                .map(toml::Value::Array)
        }
        DynamicFieldKind::Dictionary => {
            let pairs = value.as_array().ok_or_else(|| {
                io::Error::new(
                    io::ErrorKind::InvalidData,
                    format!(
                        "declaration default for {} must be an array or null",
                        field.name
                    ),
                )
            })?;
            pairs
                .iter()
                .map(|pair| {
                    let pair = pair
                        .as_array()
                        .filter(|pair| pair.len() == 2)
                        .ok_or_else(|| {
                            io::Error::new(
                                io::ErrorKind::InvalidData,
                                format!(
                                    "declaration default for {} has an invalid pair",
                                    field.name
                                ),
                            )
                        })?;
                    Ok(dictionary_row(
                        json_role_to_toml(&pair[0], field.key_tag, &field.key_layout)?,
                        json_role_to_toml(&pair[1], field.value_tag, &field.value_layout)?,
                    ))
                })
                .collect::<io::Result<Vec<_>>>()
                .map(toml::Value::Array)
        }
    }
}

fn json_role_to_toml(
    value: &JsonValue,
    tag: u8,
    layout: &[AggregateLeaf],
) -> io::Result<toml::Value> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return json_scalar_to_toml(value, tag);
    }
    json_aggregate_to_toml(value, layout)
}

fn json_aggregate_to_toml(value: &JsonValue, layout: &[AggregateLeaf]) -> io::Result<toml::Value> {
    let object = value
        .as_object()
        .ok_or_else(|| invalid_dynamic_scalar(DYNAMIC_TAG_AGGREGATE, "must be an object"))?;
    let mut flattened = std::collections::BTreeMap::new();
    flatten_json_object(object, "", &mut flattened)?;
    if flattened.len() != layout.len() {
        return Err(invalid_dynamic_scalar(
            DYNAMIC_TAG_AGGREGATE,
            "must contain exactly the declared aggregate leaves",
        ));
    }

    let mut table = toml::Table::new();
    for leaf in layout {
        let leaf_value = flattened.get(leaf.path.as_str()).ok_or_else(|| {
            invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                &format!("is missing aggregate leaf {}", leaf.path),
            )
        })?;
        table.insert(
            leaf.path.clone(),
            json_scalar_to_toml(leaf_value, leaf.tag)?,
        );
    }
    Ok(toml::Value::Table(table))
}

fn flatten_json_object<'a>(
    object: &'a serde_json::Map<String, JsonValue>,
    prefix: &str,
    flattened: &mut std::collections::BTreeMap<String, &'a JsonValue>,
) -> io::Result<()> {
    for (name, value) in object {
        if name.is_empty() {
            return Err(invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                "contains an empty member name",
            ));
        }
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        if let Some(nested) = value.as_object() {
            flatten_json_object(nested, &path, flattened)?;
        } else if flattened.insert(path.clone(), value).is_some() {
            return Err(invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                &format!("contains duplicate aggregate leaf {path}"),
            ));
        }
    }
    Ok(())
}

fn json_scalar_to_toml(value: &JsonValue, tag: u8) -> io::Result<toml::Value> {
    if value.is_null() {
        return if matches!(
            tag,
            DYNAMIC_TAG_STRING | FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF
        ) {
            Ok(null_toml_value())
        } else {
            Err(io::Error::new(
                io::ErrorKind::InvalidData,
                format!("null is not valid for dynamic scalar tag {tag}"),
            ))
        };
    }

    match tag {
        DYNAMIC_TAG_F32 => {
            let value = value.as_f64().filter(|value| (*value as f32).is_finite());
            value
                .map(toml::Value::Float)
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a finite f32"))
        }
        DYNAMIC_TAG_I32 => integer_in_range::<i32>(value, tag),
        DYNAMIC_TAG_BOOL => value
            .as_bool()
            .map(toml::Value::Boolean)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a boolean")),
        DYNAMIC_TAG_F64 => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(toml::Value::Float)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a finite f64")),
        DYNAMIC_TAG_I64 => value
            .as_i64()
            .map(toml::Value::Integer)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be an i64")),
        DYNAMIC_TAG_I16 => integer_in_range::<i16>(value, tag),
        DYNAMIC_TAG_U32 => unsigned_in_range::<u32>(value, tag),
        DYNAMIC_TAG_U64 => value
            .as_u64()
            .map(super::types::u64_to_toml)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a u64")),
        DYNAMIC_TAG_VECTOR2 => json_float_vector_to_toml(value, tag, 2),
        DYNAMIC_TAG_VECTOR3 => json_float_vector_to_toml(value, tag, 3),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => json_float_vector_to_toml(value, tag, 4),
        DYNAMIC_TAG_U8 => unsigned_in_range::<u8>(value, tag),
        DYNAMIC_TAG_STRING => value
            .as_str()
            .map(|value| toml::Value::String(value.to_owned()))
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a string")),
        DYNAMIC_TAG_I8 => integer_in_range::<i8>(value, tag),
        DYNAMIC_TAG_U16 => unsigned_in_range::<u16>(value, tag),
        DYNAMIC_TAG_CHAR => unsigned_in_range::<u16>(value, tag),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => {
            let text = value
                .as_str()
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be null or a UUID string"))?;
            if !text.is_empty() {
                uuid::Uuid::parse_str(text)
                    .map_err(|_| invalid_dynamic_scalar(tag, "contains an invalid UUID"))?;
            }
            Ok(toml::Value::String(text.to_owned()))
        }
        _ => Err(invalid_dynamic_scalar(tag, "uses an unsupported tag")),
    }
}

fn json_float_vector_to_toml(
    value: &JsonValue,
    tag: u8,
    component_count: usize,
) -> io::Result<toml::Value> {
    let components = value
        .as_array()
        .filter(|components| components.len() == component_count)
        .ok_or_else(|| {
            invalid_dynamic_scalar(
                tag,
                &format!("must be an array of exactly {component_count} numbers"),
            )
        })?;
    let mut values = Vec::with_capacity(component_count);
    for component in components {
        let component = component
            .as_f64()
            .map(|component| component as f32)
            .filter(|component| component.is_finite())
            .ok_or_else(|| {
                invalid_dynamic_scalar(tag, "contains a component outside the finite f32 range")
            })?;
        values.push(toml::Value::Float(component as f64));
    }
    Ok(toml::Value::Array(values))
}

fn integer_in_range<T>(value: &JsonValue, tag: u8) -> io::Result<toml::Value>
where
    T: TryFrom<i64>,
{
    value
        .as_i64()
        .filter(|value| T::try_from(*value).is_ok())
        .map(toml::Value::Integer)
        .ok_or_else(|| invalid_dynamic_scalar(tag, "is outside the signed integer range"))
}

fn unsigned_in_range<T>(value: &JsonValue, tag: u8) -> io::Result<toml::Value>
where
    T: TryFrom<u64>,
{
    value
        .as_u64()
        .filter(|value| T::try_from(*value).is_ok())
        .and_then(|value| i64::try_from(value).ok())
        .map(toml::Value::Integer)
        .ok_or_else(|| invalid_dynamic_scalar(tag, "is outside the unsigned integer range"))
}

fn invalid_dynamic_scalar(tag: u8, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("declaration default for dynamic scalar tag {tag} {reason}"),
    )
}

fn read_aggregate_layout(r: &mut impl Read) -> io::Result<Vec<AggregateLeaf>> {
    let leaf_count = read_u16_le(r)? as usize;
    let mut leaves = Vec::with_capacity(leaf_count);
    for _ in 0..leaf_count {
        let mut tag = [0u8; 1];
        r.read_exact(&mut tag)?;
        let path_len = read_u16_le(r)? as usize;
        let mut path_bytes = vec![0u8; path_len];
        r.read_exact(&mut path_bytes)?;
        let path = String::from_utf8(path_bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        leaves.push(AggregateLeaf { path, tag: tag[0] });
    }
    Ok(leaves)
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
