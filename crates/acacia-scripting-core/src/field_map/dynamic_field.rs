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
    toml_to_u64, u64_to_toml, AggregateLeaf, DynamicFieldEntry, DynamicFieldKind,
    DYNAMIC_TAG_AGGREGATE, DYNAMIC_TAG_BOOL, DYNAMIC_TAG_CHAR, DYNAMIC_TAG_F32, DYNAMIC_TAG_F64,
    DYNAMIC_TAG_I16, DYNAMIC_TAG_I32, DYNAMIC_TAG_I64, DYNAMIC_TAG_I8, DYNAMIC_TAG_QUATERNION,
    DYNAMIC_TAG_STRING, DYNAMIC_TAG_U16, DYNAMIC_TAG_U32, DYNAMIC_TAG_U64, DYNAMIC_TAG_U8,
    DYNAMIC_TAG_VECTOR2, DYNAMIC_TAG_VECTOR3, DYNAMIC_TAG_VECTOR4, FIELD_TAG_ASSET_REF,
    FIELD_TAG_NODE_REF, FIELD_TAG_REFERENCE_RID, MAX_REFERENCE_RID,
};

pub(crate) const NULL_MARKER_KEY: &str = "__acacia_null";
pub(crate) const DICTIONARY_KEY_FIELD: &str = "Key";
pub(crate) const DICTIONARY_VALUE_FIELD: &str = "Value";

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

pub(crate) fn dictionary_row(key: toml::Value, value: toml::Value) -> toml::Value {
    let mut row = toml::Table::new();
    row.insert(DICTIONARY_KEY_FIELD.to_owned(), key);
    row.insert(DICTIONARY_VALUE_FIELD.to_owned(), value);
    toml::Value::Table(row)
}

fn dictionary_row_values(row: &toml::Value) -> Option<(&toml::Value, &toml::Value)> {
    let row = row.as_table()?;
    if row.len() != 2 {
        return None;
    }
    Some((
        row.get(DICTIONARY_KEY_FIELD)?,
        row.get(DICTIONARY_VALUE_FIELD)?,
    ))
}

/// Convert a TOML field value into the generated binary dynamic-field format.
pub fn dynamic_toml_to_binary(value: &toml::Value, field: &DynamicFieldEntry) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    match field.kind {
        DynamicFieldKind::Scalar => {
            write_dynamic_role(&mut bytes, field.value_tag, &field.value_layout, value)?;
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            if is_null_toml_value(value) {
                write_i32(&mut bytes, -1);
                return Some(bytes);
            }
            let arr = value.as_array()?;
            write_i32(&mut bytes, i32::try_from(arr.len()).ok()?);
            for item in arr {
                write_dynamic_role(&mut bytes, field.element_tag, &field.element_layout, item)?;
            }
        }
        DynamicFieldKind::Dictionary => {
            if is_null_toml_value(value) {
                write_i32(&mut bytes, -1);
                return Some(bytes);
            }
            let rows = value.as_array()?;
            write_i32(&mut bytes, i32::try_from(rows.len()).ok()?);
            for row in rows {
                let (key, value) = dictionary_row_values(row)?;
                write_dynamic_role(&mut bytes, field.key_tag, &field.key_layout, key)?;
                write_dynamic_role(&mut bytes, field.value_tag, &field.value_layout, value)?;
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
                write_dynamic_role(&mut bytes, field.element_tag, &field.element_layout, item)?;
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
            let value = read_dynamic_role(&mut cursor, field.value_tag, &field.value_layout)?;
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
                values.push(read_dynamic_role(
                    &mut cursor,
                    field.element_tag,
                    &field.element_layout,
                )?);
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

            let mut rows = Vec::with_capacity(index.entries.len());
            for entry in index.entries {
                let key = read_role_slice(bytes.get(entry.key)?, field.key_tag, &field.key_layout)?;
                let value = read_role_slice(
                    bytes.get(entry.value?)?,
                    field.value_tag,
                    &field.value_layout,
                )?;
                rows.push(dictionary_row(key, value));
            }
            Some(toml::Value::Array(rows))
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
                .map(|entry| {
                    read_role_slice(
                        bytes.get(entry.key)?,
                        field.element_tag,
                        &field.element_layout,
                    )
                })
                .collect::<Option<Vec<_>>>()?;
            Some(toml::Value::Array(values))
        }
    }
}

/// Validate one standalone dynamic role payload. Aggregate roles are checked
/// against their flattened leaf layout, including exact body consumption and
/// the canonical encodings required by native byte equality. Non-aggregate
/// roles retain their established scalar wire semantics.
pub fn validate_dynamic_role_payload(bytes: &[u8], tag: u8, layout: &[AggregateLeaf]) -> bool {
    let mut cursor = Cursor::new(bytes);
    validate_dynamic_role_wire(&mut cursor, tag, layout) && cursor_at_end(&cursor)
}

/// Validate a complete scalar/collection payload against its field-map entry.
/// This is the mutation/default/load boundary check used before bytes enter
/// `DynamicScriptFields`.
pub fn validate_dynamic_field_payload(bytes: &[u8], field: &DynamicFieldEntry) -> bool {
    let mut cursor = Cursor::new(bytes);
    let valid = match field.kind {
        DynamicFieldKind::Scalar => {
            validate_dynamic_role_wire(&mut cursor, field.value_tag, &field.value_layout)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            validate_collection_wire(&mut cursor, field.element_tag, &field.element_layout)
        }
        DynamicFieldKind::Dictionary => {
            let Some(count) = read_i32(&mut cursor) else {
                return false;
            };
            if count == -1 {
                true
            } else if count < 0 {
                false
            } else {
                (0..count).all(|_| {
                    validate_dynamic_role_wire(&mut cursor, field.key_tag, &field.key_layout)
                        && validate_dynamic_role_wire(
                            &mut cursor,
                            field.value_tag,
                            &field.value_layout,
                        )
                })
            }
        }
    };
    valid && cursor_at_end(&cursor)
}

fn validate_collection_wire(cursor: &mut Cursor<&[u8]>, tag: u8, layout: &[AggregateLeaf]) -> bool {
    let Some(count) = read_i32(cursor) else {
        return false;
    };
    if count == -1 {
        return true;
    }
    count >= 0 && (0..count).all(|_| validate_dynamic_role_wire(cursor, tag, layout))
}

fn validate_dynamic_role_wire(
    cursor: &mut Cursor<&[u8]>,
    tag: u8,
    layout: &[AggregateLeaf],
) -> bool {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return validate_dynamic_aggregate_wire(cursor, layout);
    }
    layout.is_empty() && validate_dynamic_scalar_wire(cursor, tag, false)
}

fn validate_dynamic_aggregate_wire(cursor: &mut Cursor<&[u8]>, layout: &[AggregateLeaf]) -> bool {
    if layout.is_empty() {
        return false;
    }
    let Some(body_len) = read_i32(cursor) else {
        return false;
    };
    if body_len < 0 {
        return false;
    }
    let start = cursor.position() as usize;
    let Some(end) = start.checked_add(body_len as usize) else {
        return false;
    };
    let Some(body) = cursor.get_ref().get(start..end) else {
        return false;
    };
    let mut body_cursor = Cursor::new(body);
    if !layout
        .iter()
        .all(|leaf| validate_dynamic_scalar_wire(&mut body_cursor, leaf.tag, true))
        || !cursor_at_end(&body_cursor)
    {
        return false;
    }
    cursor.set_position(end as u64);
    true
}

fn validate_dynamic_scalar_wire(
    cursor: &mut Cursor<&[u8]>,
    tag: u8,
    require_canonical: bool,
) -> bool {
    match tag {
        DYNAMIC_TAG_F32 => read_u32(cursor)
            .is_some_and(|bits| !require_canonical || bits == canonical_f32_bits(bits)),
        DYNAMIC_TAG_I32 | DYNAMIC_TAG_U32 => read_exact::<4>(cursor).is_some(),
        DYNAMIC_TAG_BOOL => read_u8(cursor).is_some_and(|value| !require_canonical || value <= 1),
        DYNAMIC_TAG_F64 => read_u64(cursor)
            .is_some_and(|bits| !require_canonical || bits == canonical_f64_bits(bits)),
        DYNAMIC_TAG_I64 | DYNAMIC_TAG_U64 => read_exact::<8>(cursor).is_some(),
        FIELD_TAG_REFERENCE_RID => read_u64(cursor).is_some_and(|rid| rid <= MAX_REFERENCE_RID),
        DYNAMIC_TAG_I16 | DYNAMIC_TAG_U16 | DYNAMIC_TAG_CHAR => read_exact::<2>(cursor).is_some(),
        DYNAMIC_TAG_VECTOR2 => validate_float_lanes(cursor, 2, require_canonical),
        DYNAMIC_TAG_VECTOR3 => validate_float_lanes(cursor, 3, require_canonical),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => {
            validate_float_lanes(cursor, 4, require_canonical)
        }
        DYNAMIC_TAG_U8 | DYNAMIC_TAG_I8 => read_u8(cursor).is_some(),
        DYNAMIC_TAG_STRING => validate_string_wire(cursor),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => read_exact::<16>(cursor).is_some(),
        _ => false,
    }
}

fn validate_float_lanes(cursor: &mut Cursor<&[u8]>, count: usize, require_canonical: bool) -> bool {
    (0..count).all(|_| {
        read_u32(cursor).is_some_and(|bits| !require_canonical || bits == canonical_f32_bits(bits))
    })
}

fn validate_string_wire(cursor: &mut Cursor<&[u8]>) -> bool {
    let Some(length) = read_i32(cursor) else {
        return false;
    };
    if length == -1 {
        return true;
    }
    if length < 0 {
        return false;
    }
    let position = cursor.position() as usize;
    let Some(end) = position.checked_add(length as usize) else {
        return false;
    };
    let Some(bytes) = cursor.get_ref().get(position..end) else {
        return false;
    };
    if std::str::from_utf8(bytes).is_err() {
        return false;
    }
    cursor.set_position(end as u64);
    true
}

fn canonical_f32_bits(bits: u32) -> u32 {
    let value = f32::from_bits(bits);
    if value == 0.0 {
        0
    } else if value.is_nan() {
        0x7fc0_0000
    } else {
        bits
    }
}

fn canonical_f64_bits(bits: u64) -> u64 {
    let value = f64::from_bits(bits);
    if value == 0.0 {
        0
    } else if value.is_nan() {
        0x7ff8_0000_0000_0000
    } else {
        bits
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

fn read_role_slice(bytes: &[u8], tag: u8, layout: &[AggregateLeaf]) -> Option<toml::Value> {
    let mut cursor = Cursor::new(bytes);
    let value = read_dynamic_role(&mut cursor, tag, layout)?;
    cursor_at_end(&cursor).then_some(value)
}

fn write_dynamic_role(
    out: &mut Vec<u8>,
    tag: u8,
    layout: &[AggregateLeaf],
    value: &toml::Value,
) -> Option<()> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return write_dynamic_aggregate(out, value, layout);
    }
    layout.is_empty().then_some(())?;
    write_dynamic_scalar(out, tag, value)
}

fn read_dynamic_role(
    cursor: &mut Cursor<&[u8]>,
    tag: u8,
    layout: &[AggregateLeaf],
) -> Option<toml::Value> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return read_dynamic_aggregate(cursor, layout);
    }
    layout.is_empty().then_some(())?;
    read_dynamic_scalar(cursor, tag)
}

fn write_dynamic_aggregate(
    out: &mut Vec<u8>,
    value: &toml::Value,
    layout: &[AggregateLeaf],
) -> Option<()> {
    if layout.is_empty() {
        return None;
    }
    let table = value.as_table()?;
    let mut leaves = std::collections::BTreeMap::new();
    flatten_aggregate_table(table, "", layout, &mut leaves)?;
    if leaves.len() != layout.len() {
        return None;
    }

    let mut body = Vec::new();
    for leaf in layout {
        write_dynamic_scalar(&mut body, leaf.tag, *leaves.get(leaf.path.as_str())?)?;
    }
    write_i32(out, i32::try_from(body.len()).ok()?);
    out.extend_from_slice(&body);
    Some(())
}

fn flatten_aggregate_table<'a>(
    table: &'a toml::Table,
    prefix: &str,
    layout: &[AggregateLeaf],
    leaves: &mut std::collections::BTreeMap<String, &'a toml::Value>,
) -> Option<()> {
    for (name, value) in table {
        if name.is_empty() {
            return None;
        }
        let path = if prefix.is_empty() {
            name.clone()
        } else {
            format!("{prefix}.{name}")
        };
        if layout.iter().any(|leaf| leaf.path == path) {
            if leaves.insert(path, value).is_some() {
                return None;
            }
            continue;
        }
        if !layout
            .iter()
            .any(|leaf| leaf.path.starts_with(&format!("{path}.")))
        {
            return None;
        }
        flatten_aggregate_table(value.as_table()?, &path, layout, leaves)?;
    }
    Some(())
}

fn read_dynamic_aggregate(
    cursor: &mut Cursor<&[u8]>,
    layout: &[AggregateLeaf],
) -> Option<toml::Value> {
    if layout.is_empty() {
        return None;
    }
    let aggregate_start = cursor.position() as usize;
    let body_len = read_i32(cursor)?;
    if body_len < 0 {
        return None;
    }
    let start = cursor.position() as usize;
    let end = start.checked_add(body_len as usize)?;
    let body = cursor.get_ref().get(start..end)?;
    if !validate_dynamic_role_payload(
        cursor.get_ref().get(aggregate_start..end)?,
        DYNAMIC_TAG_AGGREGATE,
        layout,
    ) {
        return None;
    }
    cursor.set_position(end as u64);

    let mut body_cursor = Cursor::new(body);
    let mut table = toml::Table::new();
    for leaf in layout {
        table.insert(
            leaf.path.clone(),
            read_dynamic_scalar(&mut body_cursor, leaf.tag)?,
        );
    }
    cursor_at_end(&body_cursor).then_some(toml::Value::Table(table))
}

/// Remap node-reference strings in one authored dynamic field value, including
/// references nested in flattened aggregate roles. The callback returns a
/// replacement string only for references that belong to the instantiated
/// asset; absent replacements leave the authored value unchanged.
pub fn remap_dynamic_node_refs(
    value: &mut toml::Value,
    field: &DynamicFieldEntry,
    mut remap: impl FnMut(&str) -> Option<String>,
) {
    match field.kind {
        DynamicFieldKind::Scalar => {
            remap_role_value(value, field.value_tag, &field.value_layout, &mut remap)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            if let Some(items) = value.as_array_mut() {
                for item in items {
                    remap_role_value(item, field.element_tag, &field.element_layout, &mut remap);
                }
            }
        }
        DynamicFieldKind::Dictionary => match value {
            toml::Value::Table(entries) => {
                for (_, entry_value) in entries.iter_mut() {
                    remap_role_value(
                        entry_value,
                        field.value_tag,
                        &field.value_layout,
                        &mut remap,
                    );
                }
            }
            toml::Value::Array(rows) => {
                for row in rows {
                    if let Some(row) = row.as_table_mut() {
                        if let Some(key) = row.get_mut(DICTIONARY_KEY_FIELD) {
                            remap_role_value(key, field.key_tag, &field.key_layout, &mut remap);
                        }
                        if let Some(value) = row.get_mut(DICTIONARY_VALUE_FIELD) {
                            remap_role_value(
                                value,
                                field.value_tag,
                                &field.value_layout,
                                &mut remap,
                            );
                        }
                        continue;
                    }
                    let Some(pair) = row.as_array_mut() else {
                        continue;
                    };
                    if pair.len() != 2 {
                        continue;
                    }
                    let (key, value) = pair.split_at_mut(1);
                    remap_role_value(&mut key[0], field.key_tag, &field.key_layout, &mut remap);
                    remap_role_value(
                        &mut value[0],
                        field.value_tag,
                        &field.value_layout,
                        &mut remap,
                    );
                }
            }
            _ => {}
        },
    }
}

fn remap_role_value(
    value: &mut toml::Value,
    tag: u8,
    layout: &[AggregateLeaf],
    remap: &mut impl FnMut(&str) -> Option<String>,
) {
    if tag == FIELD_TAG_NODE_REF {
        if let toml::Value::String(stored) = value {
            if let Some(replacement) = remap(stored) {
                *stored = replacement;
            }
        }
        return;
    }
    if tag != DYNAMIC_TAG_AGGREGATE {
        return;
    }
    for leaf in layout {
        if leaf.tag != FIELD_TAG_NODE_REF {
            continue;
        }
        let Some(leaf_value) = dotted_value_mut(value, &leaf.path) else {
            continue;
        };
        if let toml::Value::String(stored) = leaf_value {
            if let Some(replacement) = remap(stored) {
                *stored = replacement;
            }
        }
    }
}

fn dotted_value_mut<'a>(value: &'a mut toml::Value, path: &str) -> Option<&'a mut toml::Value> {
    let table = value.as_table_mut()?;
    if table.contains_key(path) {
        return table.get_mut(path);
    }
    let (head, tail) = path.split_once('.')?;
    dotted_value_mut(table.get_mut(head)?, tail)
}

fn write_dynamic_scalar(out: &mut Vec<u8>, tag: u8, value: &toml::Value) -> Option<()> {
    match tag {
        DYNAMIC_TAG_F32 => {
            let mut v = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))? as f32;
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
            let mut v = value
                .as_float()
                .or_else(|| value.as_integer().map(|i| i as f64))?;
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
            let v = toml_to_u64(value)?;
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
        FIELD_TAG_REFERENCE_RID => {
            let rid = if is_null_toml_value(value) {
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
        DYNAMIC_TAG_VECTOR2 => read_dynamic_float_vector(cursor, 2),
        DYNAMIC_TAG_VECTOR3 => read_dynamic_float_vector(cursor, 3),
        DYNAMIC_TAG_VECTOR4 | DYNAMIC_TAG_QUATERNION => read_dynamic_float_vector(cursor, 4),
        DYNAMIC_TAG_U8 => Some(toml::Value::Integer(read_u8(cursor)? as i64)),
        DYNAMIC_TAG_STRING => read_dynamic_string_value(cursor),
        DYNAMIC_TAG_I8 => Some(toml::Value::Integer(read_i8(cursor)? as i64)),
        DYNAMIC_TAG_U16 => Some(toml::Value::Integer(read_u16(cursor)? as i64)),
        DYNAMIC_TAG_CHAR => Some(toml::Value::Integer(read_u16(cursor)? as i64)),
        FIELD_TAG_ASSET_REF | FIELD_TAG_NODE_REF => read_dynamic_ref(cursor),
        FIELD_TAG_REFERENCE_RID => {
            let rid = read_u64(cursor)?;
            (rid <= MAX_REFERENCE_RID).then_some(toml::Value::Integer(rid as i64))
        }
        _ => None,
    }
}

fn write_dynamic_float_vector(
    out: &mut Vec<u8>,
    value: &toml::Value,
    component_count: usize,
) -> Option<()> {
    let components = value
        .as_array()
        .filter(|components| components.len() == component_count)?;
    for component in components {
        let mut component = component
            .as_float()
            .or_else(|| component.as_integer().map(|value| value as f64))?
            as f32;
        if component == 0.0 {
            component = 0.0;
        } else if component.is_nan() {
            component = f32::NAN;
        }
        out.extend_from_slice(&component.to_le_bytes());
    }
    Some(())
}

fn read_dynamic_float_vector(
    cursor: &mut Cursor<&[u8]>,
    component_count: usize,
) -> Option<toml::Value> {
    let mut components = Vec::with_capacity(component_count);
    for _ in 0..component_count {
        components.push(toml::Value::Float(read_f32(cursor)? as f64));
    }
    Some(toml::Value::Array(components))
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
    if len == -1 {
        return Some(null_toml_value());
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
    String::from_utf8(bytes).ok().map(toml::Value::String)
}
