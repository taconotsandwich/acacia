use super::*;

pub(super) fn encode_fixed_defaults(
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
            FIELD_TAG_REFERENCE_RID => {
                if !is_null_reference_default(value) {
                    return Err(invalid_default(field, "must be null or RID zero"));
                }
                write_fixed(&mut blob, offset, &0u64.to_le_bytes(), field)?;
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

pub(super) fn encode_float_vector(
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

pub(super) fn json_f64(value: &JsonValue, field: &FieldEntry) -> io::Result<f64> {
    value
        .as_f64()
        .ok_or_else(|| invalid_default(field, "must be a JSON number"))
}

pub(super) fn write_fixed(
    blob: &mut [u8],
    offset: usize,
    bytes: &[u8],
    field: &FieldEntry,
) -> io::Result<()> {
    let end = offset
        .checked_add(bytes.len())
        .filter(|end| *end <= blob.len())
        .ok_or_else(|| invalid_default(field, "does not fit in the declared fixed blob layout"))?;
    blob[offset..end].copy_from_slice(bytes);
    Ok(())
}

pub(super) fn invalid_default(field: &FieldEntry, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!(
            "declaration default for fixed field {} {reason}",
            field.name
        ),
    )
}

pub(super) fn dynamic_default_to_value(
    value: &JsonValue,
    field: &DynamicFieldEntry,
) -> io::Result<acacia_binary::Value> {
    if value.is_null() {
        return Ok(null_value());
    }

    match field.kind {
        DynamicFieldKind::Scalar => json_role_to_value(value, field.value_tag, &field.value_layout),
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
                .map(|value| json_role_to_value(value, field.element_tag, &field.element_layout))
                .collect::<io::Result<Vec<_>>>()
                .map(acacia_binary::Value::Array)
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
                        json_role_to_value(&pair[0], field.key_tag, &field.key_layout)?,
                        json_role_to_value(&pair[1], field.value_tag, &field.value_layout)?,
                    ))
                })
                .collect::<io::Result<Vec<_>>>()
                .map(acacia_binary::Value::Array)
        }
    }
}

pub(super) fn json_role_to_value(
    value: &JsonValue,
    tag: u8,
    layout: &[AggregateLeaf],
) -> io::Result<acacia_binary::Value> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return json_scalar_to_value(value, tag);
    }
    json_aggregate_to_value(value, layout)
}

pub(super) fn json_aggregate_to_value(
    value: &JsonValue,
    layout: &[AggregateLeaf],
) -> io::Result<acacia_binary::Value> {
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

    let mut table = acacia_binary::Table::new();
    for leaf in layout {
        let leaf_value = flattened.get(leaf.path.as_str()).ok_or_else(|| {
            invalid_dynamic_scalar(
                DYNAMIC_TAG_AGGREGATE,
                &format!("is missing aggregate leaf {}", leaf.path),
            )
        })?;
        table.insert(
            leaf.path.clone(),
            json_scalar_to_value(leaf_value, leaf.tag)?,
        );
    }
    Ok(acacia_binary::Value::Table(table))
}

pub(super) fn flatten_json_object<'a>(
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

pub(super) fn json_scalar_to_value(value: &JsonValue, tag: u8) -> io::Result<acacia_binary::Value> {
    if value.is_null() {
        return if matches!(
            tag,
            DYNAMIC_TAG_STRING | FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF | FIELD_TAG_REFERENCE_RID
        ) {
            Ok(null_value())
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
                .map(acacia_binary::Value::Float)
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a finite f32"))
        }
        DYNAMIC_TAG_I32 => integer_in_range::<i32>(value, tag),
        DYNAMIC_TAG_BOOL => value
            .as_bool()
            .map(acacia_binary::Value::Boolean)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a boolean")),
        DYNAMIC_TAG_F64 => value
            .as_f64()
            .filter(|value| value.is_finite())
            .map(acacia_binary::Value::Float)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a finite f64")),
        DYNAMIC_TAG_I64 => value
            .as_i64()
            .map(acacia_binary::Value::Integer)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be an i64")),
        DYNAMIC_TAG_I16 => integer_in_range::<i16>(value, tag),
        DYNAMIC_TAG_U32 => unsigned_in_range::<u32>(value, tag),
        DYNAMIC_TAG_U64 => value
            .as_u64()
            .map(super::super::types::u64_to_value)
            .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a u64")),
        DYNAMIC_TAG_VECTOR2 => json_float_vector_to_value(value, tag, 2),
        DYNAMIC_TAG_VECTOR3 => json_float_vector_to_value(value, tag, 3),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => json_float_vector_to_value(value, tag, 4),
        DYNAMIC_TAG_U8 => unsigned_in_range::<u8>(value, tag),
        DYNAMIC_TAG_STRING => value
            .as_str()
            .map(|value| acacia_binary::Value::String(value.to_owned()))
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
            Ok(acacia_binary::Value::String(text.to_owned()))
        }
        FIELD_TAG_REFERENCE_RID => {
            let rid = value
                .as_u64()
                .filter(|rid| *rid <= MAX_REFERENCE_RID)
                .ok_or_else(|| invalid_dynamic_scalar(tag, "must be a reference RID"))?;
            Ok(acacia_binary::Value::Integer(rid as i64))
        }
        _ => Err(invalid_dynamic_scalar(tag, "uses an unsupported tag")),
    }
}

pub(super) fn json_float_vector_to_value(
    value: &JsonValue,
    tag: u8,
    component_count: usize,
) -> io::Result<acacia_binary::Value> {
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
        values.push(acacia_binary::Value::Float(component as f64));
    }
    Ok(acacia_binary::Value::Array(values))
}

pub(super) fn integer_in_range<T>(value: &JsonValue, tag: u8) -> io::Result<acacia_binary::Value>
where
    T: TryFrom<i64>,
{
    value
        .as_i64()
        .filter(|value| T::try_from(*value).is_ok())
        .map(acacia_binary::Value::Integer)
        .ok_or_else(|| invalid_dynamic_scalar(tag, "is outside the signed integer range"))
}

pub(super) fn unsigned_in_range<T>(value: &JsonValue, tag: u8) -> io::Result<acacia_binary::Value>
where
    T: TryFrom<u64>,
{
    value
        .as_u64()
        .filter(|value| T::try_from(*value).is_ok())
        .and_then(|value| i64::try_from(value).ok())
        .map(acacia_binary::Value::Integer)
        .ok_or_else(|| invalid_dynamic_scalar(tag, "is outside the unsigned integer range"))
}

pub(super) fn invalid_dynamic_scalar(tag: u8, reason: &str) -> io::Error {
    io::Error::new(
        io::ErrorKind::InvalidData,
        format!("declaration default for dynamic scalar tag {tag} {reason}"),
    )
}
