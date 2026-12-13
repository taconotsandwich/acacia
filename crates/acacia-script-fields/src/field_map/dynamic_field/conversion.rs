use std::io::Cursor;

use super::super::cursor::{read_i32, write_i32};
use super::super::hash_collection::{HashCollectionSpec, index::build_hash_collection_index};
use super::super::types::{DynamicFieldEntry, DynamicFieldKind};
use super::aggregate::{read_dynamic_role, read_role_slice, write_dynamic_role};
use super::validation::{cursor_at_end, normalize_collection_payload, null_collection_payload};
use super::{dictionary_row, dictionary_row_values, is_null_value, null_value};

/// Convert a TOML field value into the generated binary dynamic-field format.
pub fn dynamic_value_to_binary(value: &acacia_binary::Value, field: &DynamicFieldEntry) -> Option<Vec<u8>> {
    let mut bytes = Vec::new();
    match field.kind {
        DynamicFieldKind::Scalar => {
            write_dynamic_role(&mut bytes, field.value_tag, &field.value_layout, value)?;
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            if is_null_value(value) {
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
            if is_null_value(value) {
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
            if is_null_value(value) {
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
pub fn dynamic_binary_to_value(bytes: &[u8], field: &DynamicFieldEntry) -> Option<acacia_binary::Value> {
    let mut cursor = Cursor::new(bytes);
    match field.kind {
        DynamicFieldKind::Scalar => {
            let value = read_dynamic_role(&mut cursor, field.value_tag, &field.value_layout)?;
            cursor_at_end(&cursor).then_some(value)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List => {
            let count = read_i32(&mut cursor)?;
            if count == -1 {
                return cursor_at_end(&cursor).then(null_value);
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
            cursor_at_end(&cursor).then_some(acacia_binary::Value::Array(values))
        }
        DynamicFieldKind::Dictionary => {
            if null_collection_payload(bytes)? {
                return Some(null_value());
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
                let value = read_role_slice(bytes.get(entry.value?)?, field.value_tag, &field.value_layout)?;
                rows.push(dictionary_row(key, value));
            }
            Some(acacia_binary::Value::Array(rows))
        }
        DynamicFieldKind::Set => {
            if null_collection_payload(bytes)? {
                return Some(null_value());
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
                .map(|entry| read_role_slice(bytes.get(entry.key)?, field.element_tag, &field.element_layout))
                .collect::<Option<Vec<_>>>()?;
            Some(acacia_binary::Value::Array(values))
        }
    }
}
