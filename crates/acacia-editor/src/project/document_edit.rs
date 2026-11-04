//! Edits of a TOML source document at a field path such as
//! `buses[2].volume_db`, applied in place with `toml_edit` so comments,
//! ordering and untouched keys survive.

use toml_edit::{ArrayOfTables, DocumentMut, Item, Table, Value};

use crate::settings_fields::absent_settings_value;
use crate::state::{FieldPathSeg, parse_field_path};

/// One edit of the value or the array at a field path.
#[derive(Clone, Debug, PartialEq)]
pub enum DocumentEditOp {
    /// Set the value at the path, adding its key when the table lacks it. The
    /// absent settings value removes the key instead.
    Set(acacia_binary::Value),
    /// Insert `value` into the array at the path, at `index`.
    Insert {
        index: usize,
        value: acacia_binary::Value,
    },
    /// Remove the element at `index` from the array at the path.
    Remove { index: usize },
    /// Move an element of the array at the path from one index to another.
    Move { from: usize, to: usize },
}

/// Apply `op` at `path` in `document`.
pub(crate) fn apply_document_edit(
    document: &mut DocumentMut,
    path: &str,
    op: &DocumentEditOp,
) -> Result<(), String> {
    let segments = parse_field_path(path).ok_or_else(|| format!("'{path}' is not a field path"))?;
    if let DocumentEditOp::Insert { index, value } = op
        && first_section(document, &segments, *index, value, path)?
    {
        return Ok(());
    }
    let root = Slot::Table(document.as_table_mut());
    match op {
        DocumentEditOp::Set(value) => {
            let (last, parents) = segments
                .split_last()
                .expect("a parsed field path has a segment");
            set_child(slot_at(root, parents, path)?, last, value, path)
        }
        DocumentEditOp::Insert { index, value } => {
            insert_element(slot_at(root, &segments, path)?, *index, value, path)
        }
        DocumentEditOp::Remove { index } => {
            remove_element(slot_at(root, &segments, path)?, *index, path)
        }
        DocumentEditOp::Move { from, to } => {
            move_element(slot_at(root, &segments, path)?, *from, *to, path)
        }
    }
}

/// The length of the array at `path` in `document`, or `None` when the path
/// names no array.
pub(crate) fn array_len(document: &DocumentMut, path: &str) -> Option<usize> {
    let segments = parse_field_path(path)?;
    let mut item = document.as_item();
    for segment in &segments {
        item = match segment {
            FieldPathSeg::Key(key) => item.get(key.as_str())?,
            FieldPathSeg::Index(index) => item.get(*index)?,
        };
    }
    match item {
        Item::ArrayOfTables(tables) => Some(tables.len()),
        Item::Value(Value::Array(array)) => Some(array.len()),
        _ => None,
    }
}

/// A place in a document a path reaches: a standard table, an item in one,
/// or a value inside an inline array or table.
enum Slot<'a> {
    Table(&'a mut Table),
    Item(&'a mut Item),
    Value(&'a mut Value),
}

fn slot_at<'a>(slot: Slot<'a>, segments: &[FieldPathSeg], path: &str) -> Result<Slot<'a>, String> {
    let Some((segment, rest)) = segments.split_first() else {
        return Ok(slot);
    };
    let missing = || format!("'{path}' names nothing in the document");
    let child = match (slot, segment) {
        (Slot::Table(table) | Slot::Item(Item::Table(table)), FieldPathSeg::Key(key)) => {
            Slot::Item(table.get_mut(key).ok_or_else(missing)?)
        }
        (Slot::Item(Item::ArrayOfTables(tables)), FieldPathSeg::Index(index)) => {
            Slot::Table(tables.get_mut(*index).ok_or_else(missing)?)
        }
        (Slot::Item(Item::Value(value)) | Slot::Value(value), segment) => match (value, segment) {
            (Value::InlineTable(table), FieldPathSeg::Key(key)) => {
                Slot::Value(table.get_mut(key).ok_or_else(missing)?)
            }
            (Value::Array(array), FieldPathSeg::Index(index)) => {
                Slot::Value(array.get_mut(*index).ok_or_else(missing)?)
            }
            _ => return Err(shape_error(path)),
        },
        _ => return Err(shape_error(path)),
    };
    slot_at(child, rest, path)
}

fn set_child(
    parent: Slot<'_>,
    segment: &FieldPathSeg,
    value: &acacia_binary::Value,
    path: &str,
) -> Result<(), String> {
    let absent = *value == absent_settings_value();
    match (parent, segment) {
        (Slot::Table(table) | Slot::Item(Item::Table(table)), FieldPathSeg::Key(key)) => {
            if absent {
                table.remove(key);
                return Ok(());
            }
            match table.get_mut(key) {
                Some(Item::Value(existing)) => replace_value(existing, value),
                Some(item @ Item::Table(_)) => *item = Item::Table(toml_table(value, path)?),
                Some(Item::ArrayOfTables(_)) if matches!(value, acacia_binary::Value::Array(items) if items.is_empty()) =>
                {
                    table.remove(key);
                    table.insert(key, Item::Value(toml_value(value)));
                }
                Some(item @ Item::ArrayOfTables(_)) => {
                    *item = Item::ArrayOfTables(toml_tables(value, path)?)
                }
                Some(item) => *item = Item::Value(toml_value(value)),
                None => {
                    table.insert(key, new_item(value, path)?);
                }
            }
            Ok(())
        }
        (Slot::Item(Item::ArrayOfTables(tables)), FieldPathSeg::Index(index)) => {
            let table = tables
                .get_mut(*index)
                .ok_or_else(|| format!("'{path}' names nothing in the document"))?;
            *table = toml_table(value, path)?;
            Ok(())
        }
        (Slot::Item(Item::Value(parent)) | Slot::Value(parent), segment) => {
            match (parent, segment) {
                (Value::InlineTable(table), FieldPathSeg::Key(key)) => {
                    if absent {
                        table.remove(key);
                        return Ok(());
                    }
                    match table.get_mut(key) {
                        Some(existing) => replace_value(existing, value),
                        None => {
                            table.insert(key, toml_value(value));
                        }
                    }
                    Ok(())
                }
                (Value::Array(_), FieldPathSeg::Index(_)) if absent => Err(shape_error(path)),
                (Value::Array(array), FieldPathSeg::Index(index)) => {
                    let existing = array
                        .get_mut(*index)
                        .ok_or_else(|| format!("'{path}' names nothing in the document"))?;
                    replace_value(existing, value);
                    Ok(())
                }
                _ => Err(shape_error(path)),
            }
        }
        _ => Err(shape_error(path)),
    }
}

/// `value` as the item of a key a table lacks: an array of tables goes in as
/// `[[key]]` sections, which is how the rest of a document writes one.
fn new_item(value: &acacia_binary::Value, path: &str) -> Result<Item, String> {
    match value {
        acacia_binary::Value::Array(items)
            if !items.is_empty()
                && items
                    .iter()
                    .all(|item| matches!(item, acacia_binary::Value::Table(_))) =>
        {
            Ok(Item::ArrayOfTables(toml_tables(value, path)?))
        }
        // An empty table will take keys, so it goes in as a section of its own.
        acacia_binary::Value::Table(table) if table.is_empty() => {
            Ok(Item::Table(toml_table(value, path)?))
        }
        _ => Ok(Item::Value(toml_value(value))),
    }
}

/// An empty `key = []` takes its first table as a `[[key]]` section. Returns
/// whether `value` went in that way.
fn first_section(
    document: &mut DocumentMut,
    segments: &[FieldPathSeg],
    index: usize,
    value: &acacia_binary::Value,
    path: &str,
) -> Result<bool, String> {
    let Some((FieldPathSeg::Key(key), parents)) = segments.split_last() else {
        return Ok(false);
    };
    if !matches!(value, acacia_binary::Value::Table(_)) {
        return Ok(false);
    }
    let root = Slot::Table(document.as_table_mut());
    let (Slot::Table(table) | Slot::Item(Item::Table(table))) = slot_at(root, parents, path)?
    else {
        return Ok(false);
    };
    if !matches!(table.get(key), Some(Item::Value(Value::Array(array))) if array.is_empty()) {
        return Ok(false);
    }
    check_insert(index, 0, path)?;
    let mut tables = ArrayOfTables::new();
    tables.push(toml_table(value, path)?);
    table.remove(key);
    table.insert(key, Item::ArrayOfTables(tables));
    Ok(true)
}

fn insert_element(
    slot: Slot<'_>,
    index: usize,
    value: &acacia_binary::Value,
    path: &str,
) -> Result<(), String> {
    match slot {
        Slot::Item(Item::ArrayOfTables(tables)) => {
            check_insert(index, tables.len(), path)?;
            tables.insert(index, toml_table(value, path)?);
            Ok(())
        }
        Slot::Item(Item::Value(Value::Array(array))) | Slot::Value(Value::Array(array)) => {
            check_insert(index, array.len(), path)?;
            array.insert(index, toml_value(value));
            Ok(())
        }
        _ => Err(format!("'{path}' is not an array")),
    }
}

fn remove_element(slot: Slot<'_>, index: usize, path: &str) -> Result<(), String> {
    match slot {
        Slot::Item(Item::ArrayOfTables(tables)) => {
            check_index(index, tables.len(), path)?;
            tables.remove(index);
            Ok(())
        }
        Slot::Item(Item::Value(Value::Array(array))) | Slot::Value(Value::Array(array)) => {
            check_index(index, array.len(), path)?;
            array.remove(index);
            Ok(())
        }
        _ => Err(format!("'{path}' is not an array")),
    }
}

fn move_element(slot: Slot<'_>, from: usize, to: usize, path: &str) -> Result<(), String> {
    match slot {
        Slot::Item(Item::ArrayOfTables(tables)) => {
            check_index(from, tables.len(), path)?;
            check_index(to, tables.len(), path)?;
            let table = tables.remove(from);
            tables.insert(to, table);
            keep_print_order(tables);
            Ok(())
        }
        Slot::Item(Item::Value(Value::Array(array))) | Slot::Value(Value::Array(array)) => {
            check_index(from, array.len(), path)?;
            check_index(to, array.len(), path)?;
            let value = array.remove(from);
            array.insert_formatted(to, value);
            Ok(())
        }
        _ => Err(format!("'{path}' is not an array")),
    }
}

/// Give the tables of `tables` the document positions they held, in their
/// new order: a document prints its standard tables by position, so a moved
/// table would otherwise print where it was.
fn keep_print_order(tables: &mut ArrayOfTables) {
    let mut positions: Vec<isize> = tables.iter().filter_map(Table::position).collect();
    positions.sort_unstable();
    for (table, position) in tables.iter_mut().zip(positions) {
        table.set_position(Some(position));
    }
}

fn check_index(index: usize, len: usize, path: &str) -> Result<(), String> {
    if index < len {
        Ok(())
    } else {
        Err(format!("'{path}' has no element {index}"))
    }
}

fn check_insert(index: usize, len: usize, path: &str) -> Result<(), String> {
    if index <= len {
        Ok(())
    } else {
        Err(format!(
            "'{path}' has {len} elements, so nothing goes at {index}"
        ))
    }
}

fn shape_error(path: &str) -> String {
    format!("'{path}' does not match the shape of the document")
}

/// `existing` replaced by `value`, keeping the whitespace and comments around
/// it.
fn replace_value(existing: &mut Value, value: &acacia_binary::Value) {
    let decor = existing.decor().clone();
    *existing = toml_value(value);
    *existing.decor_mut() = decor;
}

/// `value` as a TOML value, its tables inline.
pub(crate) fn toml_value(value: &acacia_binary::Value) -> Value {
    match value {
        acacia_binary::Value::String(text) => text.clone().into(),
        acacia_binary::Value::Integer(number) => (*number).into(),
        acacia_binary::Value::Float(number) => (*number).into(),
        acacia_binary::Value::Boolean(flag) => (*flag).into(),
        acacia_binary::Value::Datetime(text) => text
            .parse::<toml_edit::Datetime>()
            .map(Value::from)
            .unwrap_or_else(|_| text.clone().into()),
        acacia_binary::Value::Array(items) => Value::Array(items.iter().map(toml_value).collect()),
        acacia_binary::Value::Table(table) => Value::InlineTable(
            table
                .iter()
                .map(|(key, value)| (key.clone(), toml_value(value)))
                .collect(),
        ),
    }
}

fn toml_table(value: &acacia_binary::Value, path: &str) -> Result<Table, String> {
    let acacia_binary::Value::Table(fields) = value else {
        return Err(format!("'{path}' holds a table"));
    };
    let mut table = Table::new();
    for (key, value) in fields {
        table.insert(key, Item::Value(toml_value(value)));
    }
    Ok(table)
}

fn toml_tables(value: &acacia_binary::Value, path: &str) -> Result<ArrayOfTables, String> {
    let acacia_binary::Value::Array(items) = value else {
        return Err(format!("'{path}' holds an array of tables"));
    };
    let mut tables = ArrayOfTables::new();
    for item in items {
        tables.push(toml_table(item, path)?);
    }
    Ok(tables)
}

#[cfg(test)]
#[path = "../tests/project/document_edit.rs"]
mod tests;
