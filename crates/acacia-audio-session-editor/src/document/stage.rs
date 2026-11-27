//! Write a changed document back into its source text, touching only the keys
//! that changed: comments, key order, `[[array]]` sections and everything the
//! typed document does not model stay as the author left them.

use serde::Serialize;
use toml::{Table, Value};
use toml_edit::{ArrayOfTables, DocumentMut, Item};

/// `document` as the table [`merge_document`] compares. The text serializer
/// writes an `f32` at `f32` precision, where a direct conversion widens it:
/// 0.35 would come back as 0.3499999940395355.
pub fn document_table<D: Serialize + ?Sized>(document: &D) -> Result<Table, String> {
    let text = toml::to_string(document).map_err(|error| error.to_string())?;
    toml::from_str(&text).map_err(|error| error.to_string())
}

/// `source` with the difference between `before` and `after` applied.
pub fn merge_document(source: &str, before: &Table, after: &Table) -> Result<String, String> {
    let mut document = source
        .parse::<DocumentMut>()
        .map_err(|error| error.to_string())?;
    merge_table(document.as_table_mut(), before, after);
    Ok(document.to_string())
}

fn merge_table(target: &mut toml_edit::Table, before: &Table, after: &Table) {
    for key in before.keys().filter(|key| !after.contains_key(*key)) {
        target.remove(key);
    }
    for (key, value) in after {
        let previous = before.get(key);
        if previous == Some(value) {
            continue;
        }
        match (previous, value, target.get_mut(key)) {
            (Some(Value::Table(previous)), Value::Table(next), Some(Item::Table(table))) => {
                merge_table(table, previous, next);
            }
            (
                Some(Value::Array(previous)),
                Value::Array(next),
                Some(Item::ArrayOfTables(tables)),
            ) if !next.is_empty() && next.iter().all(Value::is_table) => {
                merge_tables(tables, previous, next);
            }
            (_, value, Some(Item::Value(existing))) => {
                let decor = existing.decor().clone();
                *existing = edit_value(value);
                *existing.decor_mut() = decor;
            }
            // A section that is now a value, such as an emptied `[[array]]`
            // that must still read as `key = []`, or a key the source lacks.
            (_, value, _) => {
                target.remove(key);
                target.insert(key, Item::Value(edit_value(value)));
            }
        }
    }
}

/// Merge each table of an `[[array]]` with the element at its index, so a
/// section keeps its comments and the keys that did not change. Tables past
/// the end of `after` go, and new ones follow the last section.
fn merge_tables(tables: &mut ArrayOfTables, before: &[Value], after: &[Value]) {
    while tables.len() > after.len() {
        tables.remove(tables.len() - 1);
    }
    for (index, next) in after.iter().enumerate() {
        let Value::Table(next) = next else {
            continue;
        };
        match (tables.get_mut(index), before.get(index)) {
            (Some(table), Some(Value::Table(previous))) => merge_table(table, previous, next),
            (Some(table), _) => *table = new_table(next),
            (None, _) => tables.push(new_table(next)),
        }
    }
}

fn new_table(fields: &Table) -> toml_edit::Table {
    let mut table = toml_edit::Table::new();
    for (key, value) in fields {
        table.insert(key, Item::Value(edit_value(value)));
    }
    table
}

fn edit_value(value: &Value) -> toml_edit::Value {
    match value {
        Value::String(text) => text.as_str().into(),
        Value::Integer(number) => (*number).into(),
        Value::Float(number) => (*number).into(),
        Value::Boolean(flag) => (*flag).into(),
        Value::Datetime(when) => when
            .to_string()
            .parse()
            .unwrap_or_else(|_| when.to_string().into()),
        Value::Array(items) => {
            toml_edit::Value::Array(items.iter().map(edit_value).collect::<toml_edit::Array>())
        }
        Value::Table(fields) => toml_edit::Value::InlineTable(
            fields
                .iter()
                .map(|(key, value)| (key.as_str(), edit_value(value)))
                .collect::<toml_edit::InlineTable>(),
        ),
    }
}
