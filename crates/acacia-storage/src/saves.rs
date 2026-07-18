use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::{clock::now_unix_seconds, PersistenceError, PersistenceManager};

pub const SAVE_SCHEMA_V1: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SaveDocument {
    pub schema_version: u32,
    #[serde(default)]
    pub timestamp_unix_seconds: i64,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    #[serde(default)]
    pub data: toml::value::Table,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(deny_unknown_fields)]
pub struct SaveSlotInfo {
    pub slot_index: u32,
    pub schema_version: u32,
    pub timestamp_unix_seconds: i64,
    pub playtime_seconds: Option<f64>,
    pub thumbnail_path: Option<String>,
    pub metadata: BTreeMap<String, String>,
}

pub(super) fn write_save(
    manager: &PersistenceManager,
    slot_index: u32,
    data: toml::value::Table,
    metadata: BTreeMap<String, String>,
) -> Result<SaveSlotInfo, PersistenceError> {
    let key = manager.save_slot_key(slot_index)?;
    let document = SaveDocument {
        schema_version: SAVE_SCHEMA_V1,
        timestamp_unix_seconds: now_unix_seconds(),
        metadata,
        data,
    };
    let encoded = toml::to_string_pretty(&document)?;
    manager.backend().write(&key, encoded.as_bytes())?;
    Ok(info_from_document(slot_index, &document))
}

pub(super) fn read_save(
    manager: &PersistenceManager,
    slot_index: u32,
) -> Result<Option<SaveDocument>, PersistenceError> {
    let key = manager.save_slot_key(slot_index)?;
    let Some(bytes) = manager.backend().read(&key)? else {
        return Ok(None);
    };
    let text = String::from_utf8(bytes)?;
    let document: SaveDocument = toml::from_str(&text)?;
    if document.schema_version != SAVE_SCHEMA_V1 {
        return Err(PersistenceError::InvalidData(format!(
            "save schema version {} is unsupported; expected v1",
            document.schema_version
        )));
    }
    Ok(Some(document))
}

pub(super) fn list_save_slots(
    manager: &PersistenceManager,
) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
    let mut slots = Vec::new();
    for key in manager.backend().list_keys("saves/slot_")? {
        let Some(slot_index) = parse_slot_key(&key) else {
            continue;
        };
        if slot_index >= manager.max_save_slots() {
            continue;
        }
        let Some(document) = read_save(manager, slot_index)? else {
            continue;
        };
        slots.push(info_from_document(slot_index, &document));
    }
    slots.sort_by_key(|slot| slot.slot_index);
    Ok(slots)
}

fn info_from_document(slot_index: u32, document: &SaveDocument) -> SaveSlotInfo {
    SaveSlotInfo {
        slot_index,
        schema_version: document.schema_version,
        timestamp_unix_seconds: document.timestamp_unix_seconds,
        playtime_seconds: playtime_seconds(document),
        thumbnail_path: document.metadata.get("thumbnail_path").cloned(),
        metadata: document.metadata.clone(),
    }
}

fn playtime_seconds(document: &SaveDocument) -> Option<f64> {
    if let Some(value) = document.metadata.get("playtime_seconds") {
        if let Ok(parsed) = value.parse::<f64>() {
            return Some(parsed);
        }
    }

    match document.data.get("playtime_seconds") {
        Some(toml::Value::Float(value)) => Some(*value),
        Some(toml::Value::Integer(value)) => Some(*value as f64),
        _ => None,
    }
}

fn parse_slot_key(key: &str) -> Option<u32> {
    let tail = key.strip_prefix("saves/slot_")?;
    let number = tail.strip_suffix(".toml")?;
    number.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PersistenceManager;

    fn data(level: &str, playtime: f64) -> toml::value::Table {
        let mut table = toml::value::Table::new();
        table.insert(
            "current_level".to_string(),
            toml::Value::String(level.to_string()),
        );
        table.insert("playtime_seconds".to_string(), toml::Value::Float(playtime));
        table
    }

    #[test]
    fn save_round_trip_preserves_data_and_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        let mut metadata = BTreeMap::new();
        metadata.insert("character".to_string(), "Aria".to_string());

        manager
            .write_save(0, data("forest_temple", 7200.0), metadata.clone())
            .unwrap();
        let document = manager.read_save(0).unwrap().unwrap();

        assert_eq!(document.schema_version, SAVE_SCHEMA_V1);
        assert_eq!(document.metadata, metadata);
        assert_eq!(
            document.data.get("current_level"),
            Some(&toml::Value::String("forest_temple".to_string()))
        );
    }

    #[test]
    fn save_slots_are_isolated() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 5);

        manager
            .write_save(0, data("first", 1.0), BTreeMap::new())
            .unwrap();
        manager
            .write_save(2, data("third", 3.0), BTreeMap::new())
            .unwrap();

        assert!(manager.save_exists(0).unwrap());
        assert!(!manager.save_exists(1).unwrap());
        assert!(manager.save_exists(2).unwrap());
    }

    #[test]
    fn list_save_slots_reports_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        let mut metadata = BTreeMap::new();
        metadata.insert("character".to_string(), "Aria".to_string());
        metadata.insert("thumbnail_path".to_string(), "thumb.png".to_string());

        manager
            .write_save(2, data("forest", 12.5), metadata)
            .unwrap();
        let slots = manager.list_save_slots().unwrap();

        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].slot_index, 2);
        assert_eq!(slots[0].playtime_seconds, Some(12.5));
        assert_eq!(slots[0].thumbnail_path.as_deref(), Some("thumb.png"));
    }

    #[test]
    fn slot_index_out_of_range_errors_without_writing() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        let err = manager
            .write_save(1, data("bad", 0.0), BTreeMap::new())
            .unwrap_err();

        assert!(matches!(err, PersistenceError::InvalidSlot { .. }));
        assert!(manager.list_save_slots().unwrap().is_empty());
    }

    #[test]
    fn delete_save_removes_slot() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        manager
            .write_save(0, data("level", 1.0), BTreeMap::new())
            .unwrap();

        manager.delete_save(0).unwrap();

        assert!(!manager.save_exists(0).unwrap());
        assert!(manager.read_save(0).unwrap().is_none());
    }

    #[test]
    fn read_rejects_unsupported_save_version() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        let document = SaveDocument {
            schema_version: u32::MAX,
            timestamp_unix_seconds: now_unix_seconds(),
            metadata: BTreeMap::new(),
            data: data("unsupported", 0.0),
        };
        let encoded = toml::to_string_pretty(&document).unwrap();
        manager
            .backend()
            .write("saves/slot_0.toml", encoded.as_bytes())
            .unwrap();

        let error = manager.read_save(0).unwrap_err();
        assert!(
            matches!(error, PersistenceError::InvalidData(message) if message.contains("expected v1"))
        );
    }

    #[test]
    fn read_rejects_save_without_schema_version() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        manager
            .backend()
            .write("saves/slot_0.toml", b"timestamp_unix_seconds = 0\n")
            .unwrap();

        let error = manager.read_save(0).unwrap_err();
        assert!(matches!(error, PersistenceError::Toml(_)));
    }

    #[test]
    fn read_rejects_unknown_save_document_fields() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        manager
            .backend()
            .write(
                "saves/slot_0.toml",
                b"schema_version = 1\ntimestamp_unix_seconds = 0\nunexpected = true\n",
            )
            .unwrap();

        assert!(matches!(
            manager.read_save(0),
            Err(PersistenceError::Toml(_))
        ));
    }
}
