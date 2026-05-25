use std::collections::BTreeMap;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};

use super::{PersistenceError, PersistenceManager};

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SaveDocument {
    #[serde(default)]
    pub schema_version: u32,
    #[serde(default)]
    pub timestamp_unix_seconds: i64,
    #[serde(default)]
    pub metadata: BTreeMap<String, String>,
    #[serde(default)]
    pub data: toml::value::Table,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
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
    schema_version: u32,
    data: toml::value::Table,
    metadata: BTreeMap<String, String>,
) -> Result<SaveSlotInfo, PersistenceError> {
    let key = manager.save_slot_key(slot_index)?;
    let document = SaveDocument {
        schema_version,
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
    Ok(Some(toml::from_str(&text)?))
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

fn now_unix_seconds() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::persistence::PersistenceManager;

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
            .write_save(0, 3, data("forest_temple", 7200.0), metadata.clone())
            .unwrap();
        let document = manager.read_save(0).unwrap().unwrap();

        assert_eq!(document.schema_version, 3);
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
            .write_save(0, 1, data("first", 1.0), BTreeMap::new())
            .unwrap();
        manager
            .write_save(2, 1, data("third", 3.0), BTreeMap::new())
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
            .write_save(2, 1, data("forest", 12.5), metadata)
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
            .write_save(1, 1, data("bad", 0.0), BTreeMap::new())
            .unwrap_err();

        assert!(matches!(err, PersistenceError::InvalidSlot { .. }));
        assert!(manager.list_save_slots().unwrap().is_empty());
    }

    #[test]
    fn delete_save_removes_slot() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        manager
            .write_save(0, 1, data("level", 1.0), BTreeMap::new())
            .unwrap();

        manager.delete_save(0).unwrap();

        assert!(!manager.save_exists(0).unwrap());
        assert!(manager.read_save(0).unwrap().is_none());
    }
}
