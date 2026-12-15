use std::collections::BTreeMap;

use acacia_binary::binary_io::{
    checked_u32_len, read_bytes, read_i64, read_str32, read_u32, write_i64, write_str32, write_u32,
};
use acacia_core::{SaveDocument, SaveSlotInfo};

use super::{
    PersistenceError, SaveSystem, clock::now_unix_seconds, expect_end, expect_magic, from_binary_error, invalid,
};

const MAGIC: &[u8; 4] = b"ACSV";
const FORMAT: u32 = 0;
pub const SAVE_SCHEMA: u32 = 0;

pub(super) fn write_save(
    system: &SaveSystem,
    slot_index: u32,
    data: Vec<u8>,
    metadata: BTreeMap<String, String>,
) -> Result<SaveSlotInfo, PersistenceError> {
    let key = system.save_slot_key(slot_index)?;
    let document = SaveDocument {
        schema_version: SAVE_SCHEMA,
        timestamp_unix_seconds: now_unix_seconds(),
        metadata,
        data,
    };
    system.backend().write(&key, &encode_document(&document)?)?;
    Ok(info_from_document(slot_index, &document))
}

pub(super) fn read_save(system: &SaveSystem, slot_index: u32) -> Result<Option<SaveDocument>, PersistenceError> {
    let key = system.save_slot_key(slot_index)?;
    let Some(bytes) = system.backend().read(&key)? else {
        return Ok(None);
    };
    Ok(Some(decode_document(&bytes)?))
}

pub(super) fn list_save_slots(system: &SaveSystem) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
    let mut slots = Vec::new();
    for key in system.backend().list_keys("saves/slot_")? {
        let Some(slot_index) = parse_slot_key(&key) else {
            continue;
        };
        if slot_index >= system.max_save_slots() {
            continue;
        }
        let Some(document) = read_save(system, slot_index)? else {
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
        checked_u32_len(document.metadata.len(), "save metadata count").map_err(from_binary_error)?,
    );
    for (key, value) in &document.metadata {
        write_str32(&mut output, key).map_err(from_binary_error)?;
        write_str32(&mut output, value).map_err(from_binary_error)?;
    }
    write_u32(
        &mut output,
        checked_u32_len(document.data.len(), "save payload").map_err(from_binary_error)?,
    );
    output.extend_from_slice(&document.data);
    Ok(output)
}

fn decode_document(input: &[u8]) -> Result<SaveDocument, PersistenceError> {
    let mut pos = 0;
    expect_magic(input, &mut pos, MAGIC)?;
    let format = read_u32(input, &mut pos).map_err(from_binary_error)?;
    if format != FORMAT {
        return Err(invalid(format!(
            "save file: unsupported version {format}; expected {FORMAT}"
        )));
    }

    let schema_version = read_u32(input, &mut pos).map_err(from_binary_error)?;
    if schema_version != SAVE_SCHEMA {
        return Err(PersistenceError::UnsupportedSchema {
            expected: SAVE_SCHEMA,
            actual: schema_version,
        });
    }
    let timestamp_unix_seconds = read_i64(input, &mut pos).map_err(from_binary_error)?;
    let metadata_count = read_u32(input, &mut pos).map_err(from_binary_error)?;
    let mut metadata = BTreeMap::new();
    for _ in 0..metadata_count {
        let key = read_str32(input, &mut pos).map_err(from_binary_error)?.to_owned();
        let value = read_str32(input, &mut pos).map_err(from_binary_error)?.to_owned();
        if metadata.insert(key.clone(), value).is_some() {
            return Err(invalid(format!("duplicate save metadata key '{key}'")));
        }
    }
    let data_len = read_u32(input, &mut pos).map_err(from_binary_error)? as usize;
    let data = read_bytes(input, &mut pos, data_len)
        .map_err(from_binary_error)?
        .to_vec();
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
        timestamp: document.timestamp_unix_seconds,
        playtime_seconds: document
            .metadata
            .get("playtime_seconds")
            .and_then(|value| value.parse().ok()),
        thumbnail_path: document.metadata.get("thumbnail_path").cloned(),
        custom_metadata: document.metadata.clone(),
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
