use std::io::Cursor;

use super::super::cursor::{read_i32, write_i32};
use super::super::types::{AggregateLeaf, DYNAMIC_TAG_AGGREGATE, DynamicFieldEntry};
use super::scalar::{read_dynamic_scalar, write_dynamic_scalar};
use super::validation::{cursor_at_end, validate_dynamic_role_payload};

pub(super) fn read_role_slice(bytes: &[u8], tag: u8, layout: &[AggregateLeaf]) -> Option<acacia_binary::Value> {
    let mut cursor = Cursor::new(bytes);
    let value = read_dynamic_role(&mut cursor, tag, layout)?;
    cursor_at_end(&cursor).then_some(value)
}

pub(super) fn write_dynamic_role(
    out: &mut Vec<u8>,
    tag: u8,
    layout: &[AggregateLeaf],
    value: &acacia_binary::Value,
) -> Option<()> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return write_dynamic_aggregate(out, value, layout);
    }
    layout.is_empty().then_some(())?;
    write_dynamic_scalar(out, tag, value)
}

pub(super) fn read_dynamic_role(
    cursor: &mut Cursor<&[u8]>,
    tag: u8,
    layout: &[AggregateLeaf],
) -> Option<acacia_binary::Value> {
    if tag == DYNAMIC_TAG_AGGREGATE {
        return read_dynamic_aggregate(cursor, layout);
    }
    layout.is_empty().then_some(())?;
    read_dynamic_scalar(cursor, tag)
}

fn write_dynamic_aggregate(out: &mut Vec<u8>, value: &acacia_binary::Value, layout: &[AggregateLeaf]) -> Option<()> {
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

pub(in super::super) fn flatten_aggregate_table<'a>(
    table: &'a acacia_binary::Table,
    prefix: &str,
    layout: &[AggregateLeaf],
    leaves: &mut std::collections::BTreeMap<String, &'a acacia_binary::Value>,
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
        if !layout.iter().any(|leaf| leaf.path.starts_with(&format!("{path}."))) {
            return None;
        }
        flatten_aggregate_table(value.as_table()?, &path, layout, leaves)?;
    }
    Some(())
}

fn read_dynamic_aggregate(cursor: &mut Cursor<&[u8]>, layout: &[AggregateLeaf]) -> Option<acacia_binary::Value> {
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
    let mut table = acacia_binary::Table::new();
    for leaf in layout {
        table.insert(leaf.path.clone(), read_dynamic_scalar(&mut body_cursor, leaf.tag)?);
    }
    cursor_at_end(&body_cursor).then_some(acacia_binary::Value::Table(table))
}

/// Remap node-reference strings in one authored dynamic field value, including
/// references nested in flattened aggregate roles. The callback returns a
/// replacement string only for references that belong to the instantiated
/// asset; absent replacements leave the authored value unchanged.
pub fn remap_dynamic_node_refs(
    value: &mut acacia_binary::Value,
    field: &DynamicFieldEntry,
    mut remap: impl FnMut(&str) -> Option<String>,
) {
    let Some(shape) = super::super::reflection::script_reference_shape_for_dynamic_field(field) else {
        return;
    };
    crate::script_reference_fields::remap_reference_field_value(value, &shape, &mut remap);
}
