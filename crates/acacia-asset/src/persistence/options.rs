use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::{PersistenceError, PersistenceManager};

const OPTIONS_KEY: &str = "options.toml";

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct OptionsDocument {
    #[serde(default)]
    pub types: BTreeMap<String, OptionsEntry>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct OptionsEntry {
    #[serde(default)]
    pub timestamp_unix_seconds: i64,
    #[serde(default)]
    pub data: toml::value::Table,
}

pub(super) fn write_options(
    manager: &PersistenceManager,
    type_id: u32,
    data: toml::value::Table,
) -> Result<(), PersistenceError> {
    let mut document = load_options_document(manager)?;
    document.types.insert(
        type_id_key(type_id),
        OptionsEntry {
            timestamp_unix_seconds: now_unix_seconds(),
            data,
        },
    );
    write_options_document(manager, &document)
}

pub(super) fn read_options(
    manager: &PersistenceManager,
    type_id: u32,
) -> Result<Option<toml::value::Table>, PersistenceError> {
    let document = load_options_document(manager)?;
    Ok(document
        .types
        .get(&type_id_key(type_id))
        .map(|entry| entry.data.clone()))
}

pub(super) fn reset_options(
    manager: &PersistenceManager,
    type_id: u32,
) -> Result<(), PersistenceError> {
    let mut document = load_options_document(manager)?;
    document.types.remove(&type_id_key(type_id));
    if document.types.is_empty() {
        manager.backend().delete(OPTIONS_KEY)
    } else {
        write_options_document(manager, &document)
    }
}

fn load_options_document(
    manager: &PersistenceManager,
) -> Result<OptionsDocument, PersistenceError> {
    let Some(bytes) = manager.backend().read(OPTIONS_KEY)? else {
        return Ok(OptionsDocument::default());
    };
    let text = String::from_utf8(bytes)?;
    Ok(toml::from_str(&text)?)
}

fn write_options_document(
    manager: &PersistenceManager,
    document: &OptionsDocument,
) -> Result<(), PersistenceError> {
    let encoded = toml::to_string_pretty(document)?;
    manager.backend().write(OPTIONS_KEY, encoded.as_bytes())
}

fn type_id_key(type_id: u32) -> String {
    type_id.to_string()
}

fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use crate::persistence::PersistenceManager;

    fn options(value: &str) -> toml::value::Table {
        let mut table = toml::value::Table::new();
        table.insert(
            "quality".to_string(),
            toml::Value::String(value.to_string()),
        );
        table
    }

    #[test]
    fn options_round_trip_preserves_type_data() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);

        manager.write_options(123, options("high")).unwrap();
        let loaded = manager.read_options(123).unwrap().unwrap();

        assert_eq!(
            loaded.get("quality"),
            Some(&toml::Value::String("high".to_string()))
        );
    }

    #[test]
    fn options_types_are_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);

        manager.write_options(1, options("low")).unwrap();
        manager.write_options(2, options("ultra")).unwrap();

        assert_eq!(
            manager.read_options(1).unwrap().unwrap().get("quality"),
            Some(&toml::Value::String("low".to_string()))
        );
        assert_eq!(
            manager.read_options(2).unwrap().unwrap().get("quality"),
            Some(&toml::Value::String("ultra".to_string()))
        );
    }

    #[test]
    fn reset_options_removes_only_requested_type() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);

        manager.write_options(1, options("low")).unwrap();
        manager.write_options(2, options("ultra")).unwrap();

        manager.reset_options(1).unwrap();

        assert!(manager.read_options(1).unwrap().is_none());
        assert!(manager.read_options(2).unwrap().is_some());
    }
}
