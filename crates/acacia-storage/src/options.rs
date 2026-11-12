use std::collections::BTreeMap;

use acacia_binary::binary_io::{
    checked_u32_len, read_bytes, read_i64, read_u32, write_i64, write_u32,
};

use super::field_codec::{PersistenceFields, decode_fields, encode_fields};
use super::{
    PersistenceError, PersistenceManager, clock::now_unix_seconds, expect_end, expect_magic,
    invalid,
};

const OPTIONS_KEY: &str = "options.bin";
const MAGIC: &[u8; 4] = b"ACOP";
const FORMAT: u32 = 1;

#[derive(Debug, Clone, Default, PartialEq)]
pub struct OptionsDocument {
    pub types: BTreeMap<u32, OptionsEntry>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct OptionsEntry {
    pub timestamp_unix_seconds: i64,
    pub data: PersistenceFields,
}

pub(super) fn write_options(
    manager: &PersistenceManager,
    type_id: u32,
    data: PersistenceFields,
) -> Result<(), PersistenceError> {
    let mut document = load_options_document(manager)?;
    document.types.insert(
        type_id,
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
) -> Result<Option<PersistenceFields>, PersistenceError> {
    let document = load_options_document(manager)?;
    Ok(document.types.get(&type_id).map(|entry| entry.data.clone()))
}

pub(super) fn reset_options(
    manager: &PersistenceManager,
    type_id: u32,
) -> Result<(), PersistenceError> {
    let mut document = load_options_document(manager)?;
    document.types.remove(&type_id);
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
    decode_document(&bytes)
}

fn write_options_document(
    manager: &PersistenceManager,
    document: &OptionsDocument,
) -> Result<(), PersistenceError> {
    let encoded = encode_document(document)?;
    manager.backend().write(OPTIONS_KEY, &encoded)
}

fn encode_document(document: &OptionsDocument) -> Result<Vec<u8>, PersistenceError> {
    let mut output = Vec::new();
    output.extend_from_slice(MAGIC);
    write_u32(&mut output, FORMAT);
    write_u32(
        &mut output,
        checked_u32_len(document.types.len(), "options type count")?,
    );
    for (type_id, entry) in &document.types {
        write_u32(&mut output, *type_id);
        write_i64(&mut output, entry.timestamp_unix_seconds);
        let fields = encode_fields(&entry.data)?;
        write_u32(
            &mut output,
            checked_u32_len(fields.len(), "options field payload")?,
        );
        output.extend_from_slice(&fields);
    }
    Ok(output)
}

fn decode_document(input: &[u8]) -> Result<OptionsDocument, PersistenceError> {
    let mut pos = 0;
    expect_magic(input, &mut pos, MAGIC)?;
    let format = read_u32(input, &mut pos)?;
    if format != FORMAT {
        return Err(invalid(format!(
            "options file: unsupported version {format}; expected {FORMAT}"
        )));
    }

    let count = read_u32(input, &mut pos)?;
    let mut types = BTreeMap::new();
    for _ in 0..count {
        let type_id = read_u32(input, &mut pos)?;
        let timestamp_unix_seconds = read_i64(input, &mut pos)?;
        let fields_len = read_u32(input, &mut pos)? as usize;
        let data = decode_fields(read_bytes(input, &mut pos, fields_len)?)?;
        if types
            .insert(
                type_id,
                OptionsEntry {
                    timestamp_unix_seconds,
                    data,
                },
            )
            .is_some()
        {
            return Err(invalid(format!("duplicate options type id {type_id}")));
        }
    }
    expect_end(input, pos)?;
    Ok(OptionsDocument { types })
}

#[cfg(test)]
#[path = "tests/options/mod.rs"]
mod tests;
