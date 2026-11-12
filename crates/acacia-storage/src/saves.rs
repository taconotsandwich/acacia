use std::collections::BTreeMap;

use acacia_binary::binary_io::{
    checked_u32_len, read_bytes, read_i64, read_str32, read_u32, write_i64, write_str32, write_u32,
};
use serde::{Deserialize, Serialize};

use super::field_codec::{PersistenceFields, PersistenceValue, decode_fields, encode_fields};
use super::{
    PersistenceError, PersistenceManager, clock::now_unix_seconds, expect_end, expect_magic,
    invalid,
};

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
        write_str32(&mut output, key)?;
        write_str32(&mut output, value)?;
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
    let mut pos = 0;
    expect_magic(input, &mut pos, MAGIC)?;
    let format = read_u32(input, &mut pos)?;
    if format != FORMAT {
        return Err(invalid(format!(
            "save file: unsupported version {format}; expected {FORMAT}"
        )));
    }

    let schema_version = read_u32(input, &mut pos)?;
    if schema_version != SAVE_SCHEMA {
        return Err(PersistenceError::UnsupportedSchema {
            expected: SAVE_SCHEMA,
            actual: schema_version,
        });
    }
    let timestamp_unix_seconds = read_i64(input, &mut pos)?;
    let metadata_count = read_u32(input, &mut pos)?;
    let mut metadata = BTreeMap::new();
    for _ in 0..metadata_count {
        let key = read_str32(input, &mut pos)?.to_owned();
        let value = read_str32(input, &mut pos)?.to_owned();
        if metadata.insert(key.clone(), value).is_some() {
            return Err(invalid(format!("duplicate save metadata key '{key}'")));
        }
    }
    let fields_len = read_u32(input, &mut pos)? as usize;
    let data = decode_fields(read_bytes(input, &mut pos, fields_len)?)?;
    expect_end(input, pos)?;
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
    if let Some(value) = document.metadata.get("playtime_seconds")
        && let Ok(parsed) = value.parse::<f64>()
    {
        return Some(parsed);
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
#[path = "tests/saves/mod.rs"]
mod tests;
