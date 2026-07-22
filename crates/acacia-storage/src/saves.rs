use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};

use super::binary::{checked_u32_len, invalid, write_i64, write_string, write_u32, Reader};
use super::field_codec::{decode_fields, encode_fields, PersistenceFields, PersistenceValue};
use super::{clock::now_unix_seconds, PersistenceError, PersistenceManager};

const MAGIC: &[u8; 4] = b"ACSV";
const FORMAT: u32 = 1;
pub const SAVE_SCHEMA: u32 = 1;

#[derive(Debug, Clone, PartialEq)]
pub struct SaveDocument {
    pub schema_version: u32,
    pub timestamp_unix_seconds: i64,
    pub metadata: BTreeMap<String, String>,
    pub data: PersistenceFields,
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
    data: PersistenceFields,
    metadata: BTreeMap<String, String>,
) -> Result<SaveSlotInfo, PersistenceError> {
    let key = manager.save_slot_key(slot_index)?;
    let document = SaveDocument {
        schema_version: SAVE_SCHEMA,
        timestamp_unix_seconds: now_unix_seconds(),
        metadata,
        data,
    };
    manager
        .backend()
        .write(&key, &encode_document(&document)?)?;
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
    Ok(Some(decode_document(&bytes)?))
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

fn encode_document(document: &SaveDocument) -> Result<Vec<u8>, PersistenceError> {
    let mut output = Vec::new();
    output.extend_from_slice(MAGIC);
    write_u32(&mut output, FORMAT);
    write_u32(&mut output, document.schema_version);
    write_i64(&mut output, document.timestamp_unix_seconds);
    write_u32(
        &mut output,
        checked_u32_len(document.metadata.len(), "save metadata count")?,
    );
    for (key, value) in &document.metadata {
        write_string(&mut output, key)?;
        write_string(&mut output, value)?;
    }
    let fields = encode_fields(&document.data)?;
    write_u32(
        &mut output,
        checked_u32_len(fields.len(), "save field payload")?,
    );
    output.extend_from_slice(&fields);
    Ok(output)
}

fn decode_document(input: &[u8]) -> Result<SaveDocument, PersistenceError> {
    let mut reader = Reader::new(input);
    reader.expect_magic(MAGIC)?;
    let format = reader.read_u32()?;
    if format != FORMAT {
        return Err(invalid(format!(
            "save format {format} is unsupported; expected {FORMAT}"
        )));
    }

    let schema_version = reader.read_u32()?;
    if schema_version != SAVE_SCHEMA {
        return Err(invalid(format!(
            "save schema {schema_version} is unsupported; expected {SAVE_SCHEMA}"
        )));
    }
    let timestamp_unix_seconds = reader.read_i64()?;
    let metadata_count = reader.read_u32()?;
    let mut metadata = BTreeMap::new();
    for _ in 0..metadata_count {
        let key = reader.read_string()?;
        let value = reader.read_string()?;
        if metadata.insert(key.clone(), value).is_some() {
            return Err(invalid(format!("duplicate save metadata key '{key}'")));
        }
    }
    let fields_len = reader.read_u32()? as usize;
    let data = decode_fields(reader.read_bytes(fields_len)?)?;
    reader.expect_end()?;
    Ok(SaveDocument {
        schema_version,
        timestamp_unix_seconds,
        metadata,
        data,
    })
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
        Some(PersistenceValue::Float(value)) => Some(*value),
        Some(PersistenceValue::Integer(value)) => Some(*value as f64),
        _ => None,
    }
}

fn parse_slot_key(key: &str) -> Option<u32> {
    let tail = key.strip_prefix("saves/slot_")?;
    let number = tail.strip_suffix(".bin")?;
    number.parse().ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::PersistenceManager;

    fn data(level: &str, playtime: f64) -> PersistenceFields {
        PersistenceFields::from([
            (
                "current_level".to_owned(),
                PersistenceValue::String(level.to_owned()),
            ),
            (
                "playtime_seconds".to_owned(),
                PersistenceValue::Float(playtime),
            ),
        ])
    }

    #[test]
    fn save_round_trip_preserves_data_and_metadata() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        let metadata = BTreeMap::from([("character".to_owned(), "Aria".to_owned())]);

        manager
            .write_save(0, data("forest_temple", 7200.0), metadata.clone())
            .unwrap();
        let document = manager.read_save(0).unwrap().unwrap();

        assert_eq!(document.schema_version, SAVE_SCHEMA);
        assert_eq!(document.metadata, metadata);
        assert_eq!(
            document.data.get("current_level"),
            Some(&PersistenceValue::String("forest_temple".to_owned()))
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
        let metadata = BTreeMap::from([
            ("character".to_owned(), "Aria".to_owned()),
            ("thumbnail_path".to_owned(), "thumb.png".to_owned()),
        ]);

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
        let error = manager
            .write_save(1, data("bad", 0.0), BTreeMap::new())
            .unwrap_err();

        assert!(matches!(error, PersistenceError::InvalidSlot { .. }));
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
    fn read_rejects_unsupported_save_schema() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        let document = SaveDocument {
            schema_version: u32::MAX,
            timestamp_unix_seconds: now_unix_seconds(),
            metadata: BTreeMap::new(),
            data: data("unsupported", 0.0),
        };
        manager
            .backend()
            .write("saves/slot_0.bin", &encode_document(&document).unwrap())
            .unwrap();

        assert!(matches!(
            manager.read_save(0),
            Err(PersistenceError::InvalidData(message)) if message.contains("expected 1")
        ));
    }

    #[test]
    fn read_rejects_text_and_trailing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        manager
            .backend()
            .write("saves/slot_0.bin", b"schema_version = 1\n")
            .unwrap();
        assert!(matches!(
            manager.read_save(0),
            Err(PersistenceError::InvalidData(_))
        ));

        let document = SaveDocument {
            schema_version: SAVE_SCHEMA,
            timestamp_unix_seconds: 0,
            metadata: BTreeMap::new(),
            data: PersistenceFields::new(),
        };
        let mut encoded = encode_document(&document).unwrap();
        encoded.push(0);
        manager
            .backend()
            .write("saves/slot_0.bin", &encoded)
            .unwrap();
        assert!(matches!(
            manager.read_save(0),
            Err(PersistenceError::InvalidData(_))
        ));
    }

    #[test]
    fn old_save_key_is_not_loaded_or_listed() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 1);
        manager
            .backend()
            .write("saves/slot_0.toml", b"schema_version = 1\n")
            .unwrap();

        assert!(manager.read_save(0).unwrap().is_none());
        assert!(manager.list_save_slots().unwrap().is_empty());
    }
}
