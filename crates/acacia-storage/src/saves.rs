use std::collections::BTreeMap;

use acacia_binary::binary_io::{
    checked_u32_len, read_bytes, read_i32, read_i64, read_str32, read_u8, read_u32, write_i64, write_str32, write_u8,
    write_u32,
};
use acacia_core::{SaveDocument, SavePayload, SaveSlotInfo, SaveThumbnail, validate_slot_name};

use super::{
    PersistenceError, SaveSystem, clock::now_unix_seconds, expect_end, expect_magic, from_binary_error, invalid,
};

const MAGIC: &[u8; 4] = b"ACSV";
const FORMAT: u32 = 0;
const SLOT_PREFIX: &str = "saves/";
const SLOT_SUFFIX: &str = ".bin";

/// The backend key of the slot named `slot`, once the name is valid.
pub(super) fn slot_key(slot: &str) -> Result<String, PersistenceError> {
    validate_slot_name(slot)?;
    Ok(format!("{SLOT_PREFIX}{slot}{SLOT_SUFFIX}"))
}

/// The slot a backend key holds, when the key is one a slot name makes.
fn slot_name(key: &str) -> Option<&str> {
    let name = key.strip_prefix(SLOT_PREFIX)?.strip_suffix(SLOT_SUFFIX)?;
    validate_slot_name(name).ok().map(|()| name)
}

/// The names of the occupied slots, in name order.
fn slot_names(system: &SaveSystem) -> Result<Vec<String>, PersistenceError> {
    let mut names: Vec<String> = system
        .backend()
        .list_keys(SLOT_PREFIX)?
        .iter()
        .filter_map(|key| slot_name(key))
        .map(str::to_owned)
        .collect();
    names.sort();
    names.dedup();
    Ok(names)
}

pub(super) fn write_save(
    system: &SaveSystem,
    slot: &str,
    payload: SavePayload,
) -> Result<SaveSlotInfo, PersistenceError> {
    let key = slot_key(slot)?;
    let occupied = slot_names(system)?;
    if !occupied.iter().any(|name| name == slot) && occupied.len() >= system.max_save_slots() as usize {
        return Err(PersistenceError::SlotLimitReached {
            max_save_slots: system.max_save_slots(),
        });
    }
    let document = SaveDocument {
        data_version: payload.data_version,
        timestamp_unix_seconds: now_unix_seconds(),
        metadata: payload.metadata,
        thumbnail: payload.thumbnail,
        data: payload.data,
    };
    system.backend().write(&key, &encode_document(&document)?)?;
    Ok(info_from_document(slot, document))
}

pub(super) fn read_save(system: &SaveSystem, slot: &str) -> Result<Option<SaveDocument>, PersistenceError> {
    let key = slot_key(slot)?;
    let Some(bytes) = system.backend().read(&key)? else {
        return Ok(None);
    };
    Ok(Some(decode_document(&bytes)?))
}

pub(super) fn list_save_slots(system: &SaveSystem) -> Result<Vec<SaveSlotInfo>, PersistenceError> {
    let mut slots = Vec::new();
    for name in slot_names(system)? {
        let Some(document) = read_save(system, &name)? else {
            continue;
        };
        slots.push(info_from_document(&name, document));
    }
    Ok(slots)
}

fn encode_document(document: &SaveDocument) -> Result<Vec<u8>, PersistenceError> {
    let data_version = u32::try_from(document.data_version)
        .map_err(|_| invalid(format!("save data version {} is negative", document.data_version)))?;
    let mut output = Vec::new();
    output.extend_from_slice(MAGIC);
    write_u32(&mut output, FORMAT);
    write_u32(&mut output, data_version);
    write_i64(&mut output, document.timestamp_unix_seconds);
    write_u32(
        &mut output,
        checked_u32_len(document.metadata.len(), "save metadata count").map_err(from_binary_error)?,
    );
    for (key, value) in &document.metadata {
        write_str32(&mut output, key).map_err(from_binary_error)?;
        write_str32(&mut output, value).map_err(from_binary_error)?;
    }
    match &document.thumbnail {
        None => write_u8(&mut output, 0),
        Some(thumbnail) => {
            write_u8(&mut output, 1);
            write_u32(&mut output, thumbnail.width());
            write_u32(&mut output, thumbnail.height());
            output.extend_from_slice(thumbnail.pixels());
        }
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

    let data_version = read_i32(input, &mut pos).map_err(from_binary_error)?;
    if data_version < 0 {
        return Err(invalid(format!("save data version {data_version} is negative")));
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
    let thumbnail = match read_u8(input, &mut pos).map_err(from_binary_error)? {
        0 => None,
        1 => Some(decode_thumbnail(input, &mut pos)?),
        flag => return Err(invalid(format!("save thumbnail flag {flag} is neither 0 nor 1"))),
    };
    let data_len = read_u32(input, &mut pos).map_err(from_binary_error)? as usize;
    let data = read_bytes(input, &mut pos, data_len)
        .map_err(from_binary_error)?
        .to_vec();
    expect_end(input, pos)?;
    Ok(SaveDocument {
        data_version,
        timestamp_unix_seconds,
        metadata,
        thumbnail,
        data,
    })
}

/// The thumbnail's size, then its RGBA8 pixels, whose length the size gives.
fn decode_thumbnail(input: &[u8], pos: &mut usize) -> Result<SaveThumbnail, PersistenceError> {
    let width = read_u32(input, pos).map_err(from_binary_error)?;
    let height = read_u32(input, pos).map_err(from_binary_error)?;
    let len = (width as usize)
        .checked_mul(height as usize)
        .and_then(|count| count.checked_mul(4))
        .ok_or_else(|| invalid(format!("a {width}x{height} save thumbnail is too large")))?;
    let pixels = read_bytes(input, pos, len).map_err(from_binary_error)?.to_vec();
    SaveThumbnail::new(width, height, pixels).map_err(|error| invalid(error.to_string()))
}

fn info_from_document(slot: &str, document: SaveDocument) -> SaveSlotInfo {
    SaveSlotInfo {
        name: slot.to_owned(),
        data_version: document.data_version,
        timestamp: document.timestamp_unix_seconds,
        playtime_seconds: document
            .metadata
            .get("playtime_seconds")
            .and_then(|value| value.parse().ok()),
        thumbnail: document.thumbnail,
        custom_metadata: document.metadata,
    }
}

#[cfg(test)]
#[path = "tests/saves/mod.rs"]
mod tests;
