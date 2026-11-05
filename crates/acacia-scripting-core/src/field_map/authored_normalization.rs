//! Canonical dotted-path normalization for one authored script-field layer.

use super::dynamic_field::{DICTIONARY_KEY_FIELD, DICTIONARY_VALUE_FIELD, is_null_value};
use super::types::{
    AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry, DynamicFieldKind, FieldBlobEntry,
};

/// Rewrite every recognized canonical path in one authored layer to its flat form.
/// Unknown data is retained verbatim.
/// Multiple physical occurrences of one logical field are rejected even when
/// their values are equal.
pub fn canonicalize_authored_script_table(
    table: &acacia_binary::Table,
    entry: &FieldBlobEntry,
) -> Result<acacia_binary::Table, String> {
    let mut normalized = table.clone();
    for field in &entry.fields {
        normalize_path(&mut normalized, &field.name, "script field")?;
    }
    for field in &entry.dynamic_fields {
        let Some(mut value) = take_logical_value(&mut normalized, &field.name, "script field")?
        else {
            continue;
        };
        normalize_dynamic_aggregates(&mut value, field)?;
        normalized.insert(field.name.clone(), value);
    }
    Ok(normalized)
}

fn normalize_path(
    table: &mut acacia_binary::Table,
    canonical: &str,
    label: &str,
) -> Result<(), String> {
    let Some(value) = take_logical_value(table, canonical, label)? else {
        return Ok(());
    };
    table.insert(canonical.to_owned(), value);
    Ok(())
}

fn take_logical_value(
    table: &mut acacia_binary::Table,
    canonical: &str,
    label: &str,
) -> Result<Option<acacia_binary::Value>, String> {
    let mut occurrences = Vec::new();
    if table.contains_key(canonical) {
        occurrences.push(Occurrence::Literal(canonical));
    }
    if canonical.contains('.') && nested_value(table, canonical).is_some() {
        occurrences.push(Occurrence::Nested(canonical));
    }

    match occurrences.as_slice() {
        [] => Ok(None),
        [Occurrence::Literal(path)] => Ok(table.remove(*path)),
        [Occurrence::Nested(path)] => Ok(remove_nested_value(table, path)),
        _ => Err(format!(
            "{label} {canonical:?} appears in both literal and dotted-table form"
        )),
    }
}

#[derive(Clone, Copy)]
enum Occurrence<'a> {
    Literal(&'a str),
    Nested(&'a str),
}

fn nested_value<'a>(
    table: &'a acacia_binary::Table,
    path: &str,
) -> Option<&'a acacia_binary::Value> {
    let mut segments = path.split('.');
    let first = segments.next()?;
    let mut value = table.get(first)?;
    for segment in segments {
        value = value.as_table()?.get(segment)?;
    }
    Some(value)
}

fn remove_nested_value(
    table: &mut acacia_binary::Table,
    path: &str,
) -> Option<acacia_binary::Value> {
    let segments = path.split('.').collect::<Vec<_>>();
    remove_nested_segments(table, &segments)
}

fn remove_nested_segments(
    table: &mut acacia_binary::Table,
    segments: &[&str],
) -> Option<acacia_binary::Value> {
    let (head, tail) = segments.split_first()?;
    if tail.is_empty() {
        return table.remove(*head);
    }
    let (value, remove_child) = {
        let child = table.get_mut(*head)?.as_table_mut()?;
        let value = remove_nested_segments(child, tail)?;
        (value, child.is_empty())
    };
    if remove_child {
        table.remove(*head);
    }
    Some(value)
}

fn normalize_dynamic_aggregates(
    value: &mut acacia_binary::Value,
    field: &DynamicFieldEntry,
) -> Result<(), String> {
    match field.kind {
        DynamicFieldKind::Scalar => {
            normalize_role(value, field.value_tag, &field.value_layout, &field.name)
        }
        DynamicFieldKind::Array | DynamicFieldKind::List | DynamicFieldKind::Set => {
            if is_null_value(value) {
                return Ok(());
            }
            let Some(items) = value.as_array_mut() else {
                return Ok(());
            };
            for (index, item) in items.iter_mut().enumerate() {
                normalize_role(
                    item,
                    field.element_tag,
                    &field.element_layout,
                    &format!("{}[{index}]", field.name),
                )?;
            }
            Ok(())
        }
        DynamicFieldKind::Dictionary => normalize_dictionary_aggregates(value, field),
    }
}

fn normalize_dictionary_aggregates(
    value: &mut acacia_binary::Value,
    field: &DynamicFieldEntry,
) -> Result<(), String> {
    if is_null_value(value) {
        return Ok(());
    }
    match value {
        acacia_binary::Value::Array(rows) => {
            for (index, row) in rows.iter_mut().enumerate() {
                if let Some(row) = row.as_table_mut() {
                    if let Some(key) = row.get_mut(DICTIONARY_KEY_FIELD) {
                        normalize_role(
                            key,
                            field.key_tag,
                            &field.key_layout,
                            &format!("{}[{index}].Key", field.name),
                        )?;
                    }
                    if let Some(value) = row.get_mut(DICTIONARY_VALUE_FIELD) {
                        normalize_role(
                            value,
                            field.value_tag,
                            &field.value_layout,
                            &format!("{}[{index}].Value", field.name),
                        )?;
                    }
                    continue;
                }
                let Some(pair) = row.as_array_mut().filter(|pair| pair.len() == 2) else {
                    continue;
                };
                let (key, value) = pair.split_at_mut(1);
                normalize_role(
                    &mut key[0],
                    field.key_tag,
                    &field.key_layout,
                    &format!("{}[{index}].Key", field.name),
                )?;
                normalize_role(
                    &mut value[0],
                    field.value_tag,
                    &field.value_layout,
                    &format!("{}[{index}].Value", field.name),
                )?;
            }
        }
        acacia_binary::Value::Table(entries) => {
            for (key, value) in entries {
                normalize_role(
                    value,
                    field.value_tag,
                    &field.value_layout,
                    &format!("{}.Value[{key:?}]", field.name),
                )?;
            }
        }
        _ => {}
    }
    Ok(())
}

fn normalize_role(
    value: &mut acacia_binary::Value,
    tag: u8,
    layout: &[AggregateLeaf],
    context: &str,
) -> Result<(), String> {
    if tag != DYNAMIC_TAG_AGGREGATE {
        return Ok(());
    }
    let Some(table) = value.as_table() else {
        return Ok(());
    };
    let mut normalized = table.clone();
    for leaf in layout {
        normalize_path(
            &mut normalized,
            &leaf.path,
            &format!("aggregate leaf in {context}"),
        )?;
    }
    *value = acacia_binary::Value::Table(normalized);
    Ok(())
}

#[cfg(test)]
#[path = "../tests/field_map/authored_normalization/mod.rs"]
mod tests;
