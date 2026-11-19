//! Write a changed document back into its source text, touching only the keys
//! that changed: comments, key order and everything the typed document does
//! not model stay as the author left them.

use toml::{Table, Value};
use toml_edit::{DocumentMut, Item};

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
        if let (Some(Value::Table(previous)), Value::Table(next), Some(Item::Table(table))) =
            (previous, value, target.get_mut(key))
        {
            merge_table(table, previous, next);
            continue;
        }
        target.insert(key, Item::Value(edit_value(value)));
    }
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
