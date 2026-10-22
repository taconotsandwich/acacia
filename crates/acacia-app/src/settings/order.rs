use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_binary::{Table, Value};

pub const SETTINGS_TABLE_ORDER_KEY: &str = "__acacia_table_order";

pub fn settings_table_key_order(root: &Table, path: &[&str]) -> Result<Vec<String>, String> {
    let mut table = root;
    for key in path {
        table = table
            .get(*key)
            .and_then(Value::as_table)
            .ok_or_else(|| "ordered settings table is missing".to_string())?;
    }
    let actual = table
        .keys()
        .filter(|key| !path.is_empty() || key.as_str() != SETTINGS_TABLE_ORDER_KEY)
        .cloned()
        .collect::<Vec<_>>();
    let Some(metadata) = root.get(SETTINGS_TABLE_ORDER_KEY) else {
        return if actual.len() < 2 {
            Ok(actual)
        } else {
            Err("settings table declaration order is missing".to_string())
        };
    };
    let entries = metadata
        .as_array()
        .ok_or_else(|| "settings table declaration order is not an array".to_string())?;
    let expected_path = path
        .iter()
        .map(|key| Value::String((*key).to_string()))
        .collect::<Vec<_>>();
    let mut seen_paths = Vec::new();
    let mut selected = None;
    for entry in entries {
        let entry = entry.as_table().ok_or_else(|| {
            "settings table declaration order contains a non-table entry".to_string()
        })?;
        let entry_path = entry
            .get("path")
            .and_then(Value::as_array)
            .ok_or_else(|| "settings table declaration order has no path".to_string())?;
        if entry_path
            .iter()
            .any(|segment| !matches!(segment, Value::String(_) | Value::Integer(0..)))
        {
            return Err("settings table declaration order contains an invalid path".to_string());
        }
        if seen_paths.contains(&entry_path) {
            return Err("settings table declaration order contains a duplicate path".to_string());
        }
        seen_paths.push(entry_path);
        let order = entry
            .get("keys")
            .and_then(Value::as_array)
            .ok_or_else(|| "settings table declaration order has no keys".to_string())?;
        let keys = order
            .iter()
            .map(|key| key.as_str().map(ToString::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or_else(|| {
                "settings table declaration order contains a non-string key".to_string()
            })?;
        let mut sorted = keys.clone();
        sorted.sort();
        if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err("settings table declaration order contains a duplicate key".to_string());
        }
        if entry_path == &expected_path {
            if sorted != actual {
                return Err("settings table declaration order does not match its keys".to_string());
            }
            selected = Some(keys);
        }
    }
    let keys = selected.ok_or_else(|| "settings table declaration order is missing".to_string())?;
    Ok(keys)
}

#[cfg(any(feature = "authoring", test))]
pub(super) fn capture_table_order(table: &toml::de::DeTable<'_>) -> Value {
    let mut entries = Vec::new();
    record_table(table, &mut Vec::new(), &mut entries);
    Value::Array(entries)
}

#[cfg(any(feature = "authoring", test))]
fn record_table(table: &toml::de::DeTable<'_>, path: &mut Vec<Value>, entries: &mut Vec<Value>) {
    let mut fields = table.iter().collect::<Vec<_>>();
    fields.sort_by_key(|(key, _)| key.span().start);
    let keys = fields
        .iter()
        .map(|(key, _)| Value::String(key.get_ref().to_string()))
        .collect();
    entries.push(Value::Table(Table::from([
        ("path".to_string(), Value::Array(path.clone())),
        ("keys".to_string(), Value::Array(keys)),
    ])));
    for (key, value) in fields {
        path.push(Value::String(key.get_ref().to_string()));
        record_value(value.get_ref(), path, entries);
        path.pop();
    }
}

#[cfg(any(feature = "authoring", test))]
fn record_value(value: &toml::de::DeValue<'_>, path: &mut Vec<Value>, entries: &mut Vec<Value>) {
    if let Some(table) = value.as_table() {
        record_table(table, path, entries);
    } else if let Some(array) = value.as_array() {
        for (index, value) in array.iter().enumerate() {
            path.push(Value::Integer(
                i64::try_from(index).expect("parsed settings array length fits i64"),
            ));
            record_value(value.get_ref(), path, entries);
            path.pop();
        }
    }
}
