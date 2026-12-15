use alloc::string::{String, ToString};
use alloc::vec::Vec;

use acacia_binary::{Table, Value};

pub const SETTINGS_TABLE_ORDER_KEY: &str = "__acacia_table_order";

#[derive(Clone, Copy, Debug, Eq, PartialEq, thiserror::Error)]
pub enum SettingsTableOrderError {
    #[error("ordered settings table is missing")]
    MissingTable,
    #[error("settings table declaration order is missing")]
    MissingOrder,
    #[error("settings table declaration order is not an array")]
    OrderNotArray,
    #[error("settings table declaration order contains a non-table entry")]
    NonTableEntry,
    #[error("settings table declaration order has no path")]
    MissingPath,
    #[error("settings table declaration order contains an invalid path")]
    InvalidPath,
    #[error("settings table declaration order contains a duplicate path")]
    DuplicatePath,
    #[error("settings table declaration order has no keys")]
    MissingKeys,
    #[error("settings table declaration order contains a non-string key")]
    NonStringKey,
    #[error("settings table declaration order contains a duplicate key")]
    DuplicateKey,
    #[error("settings table declaration order does not match its keys")]
    KeysMismatch,
}

pub fn settings_table_key_order(root: &Table, path: &[&str]) -> Result<Vec<String>, SettingsTableOrderError> {
    let mut table = root;
    for key in path {
        table = table
            .get(*key)
            .and_then(Value::as_table)
            .ok_or(SettingsTableOrderError::MissingTable)?;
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
            Err(SettingsTableOrderError::MissingOrder)
        };
    };
    let entries = metadata.as_array().ok_or(SettingsTableOrderError::OrderNotArray)?;
    let expected_path = path
        .iter()
        .map(|key| Value::String((*key).to_string()))
        .collect::<Vec<_>>();
    let mut seen_paths = Vec::new();
    let mut selected = None;
    for entry in entries {
        let entry = entry.as_table().ok_or(SettingsTableOrderError::NonTableEntry)?;
        let entry_path = entry
            .get("path")
            .and_then(Value::as_array)
            .ok_or(SettingsTableOrderError::MissingPath)?;
        if entry_path
            .iter()
            .any(|segment| !matches!(segment, Value::String(_) | Value::Integer(0..)))
        {
            return Err(SettingsTableOrderError::InvalidPath);
        }
        if seen_paths.contains(&entry_path) {
            return Err(SettingsTableOrderError::DuplicatePath);
        }
        seen_paths.push(entry_path);
        let order = entry
            .get("keys")
            .and_then(Value::as_array)
            .ok_or(SettingsTableOrderError::MissingKeys)?;
        let keys = order
            .iter()
            .map(|key| key.as_str().map(ToString::to_string))
            .collect::<Option<Vec<_>>>()
            .ok_or(SettingsTableOrderError::NonStringKey)?;
        let mut sorted = keys.clone();
        sorted.sort();
        if sorted.windows(2).any(|pair| pair[0] == pair[1]) {
            return Err(SettingsTableOrderError::DuplicateKey);
        }
        if entry_path == &expected_path {
            if sorted != actual {
                return Err(SettingsTableOrderError::KeysMismatch);
            }
            selected = Some(keys);
        }
    }
    let keys = selected.ok_or(SettingsTableOrderError::MissingOrder)?;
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
