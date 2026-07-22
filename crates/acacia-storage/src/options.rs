use std::collections::BTreeMap;

use super::binary::{checked_u32_len, invalid, write_i64, write_u32, Reader};
use super::field_codec::{decode_fields, encode_fields, PersistenceFields};
use super::{clock::now_unix_seconds, PersistenceError, PersistenceManager};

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
    let mut reader = Reader::new(input);
    reader.expect_magic(MAGIC)?;
    let format = reader.read_u32()?;
    if format != FORMAT {
        return Err(invalid(format!(
            "options format {format} is unsupported; expected {FORMAT}"
        )));
    }

    let count = reader.read_u32()?;
    let mut types = BTreeMap::new();
    for _ in 0..count {
        let type_id = reader.read_u32()?;
        let timestamp_unix_seconds = reader.read_i64()?;
        let fields_len = reader.read_u32()? as usize;
        let data = decode_fields(reader.read_bytes(fields_len)?)?;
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
    reader.expect_end()?;
    Ok(OptionsDocument { types })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{PersistenceManager, PersistenceValue};

    fn options(value: &str) -> PersistenceFields {
        PersistenceFields::from([(
            "quality".to_owned(),
            PersistenceValue::String(value.to_owned()),
        )])
    }

    #[test]
    fn options_round_trip_preserves_type_data() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);

        manager.write_options(123, options("high")).unwrap();
        let loaded = manager.read_options(123).unwrap().unwrap();

        assert_eq!(
            loaded.get("quality"),
            Some(&PersistenceValue::String("high".to_owned()))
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
            Some(&PersistenceValue::String("low".to_owned()))
        );
        assert_eq!(
            manager.read_options(2).unwrap().unwrap().get("quality"),
            Some(&PersistenceValue::String("ultra".to_owned()))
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

    #[test]
    fn options_reject_text_and_trailing_bytes() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        manager
            .backend()
            .write(OPTIONS_KEY, b"[types.1]\nquality = 'high'\n")
            .unwrap();
        assert!(matches!(
            manager.read_options(1),
            Err(PersistenceError::InvalidData(_))
        ));

        let mut encoded = encode_document(&OptionsDocument::default()).unwrap();
        encoded.push(0);
        manager.backend().write(OPTIONS_KEY, &encoded).unwrap();
        assert!(matches!(
            manager.read_options(1),
            Err(PersistenceError::InvalidData(_))
        ));
    }

    #[test]
    fn old_options_key_is_not_loaded() {
        let dir = tempfile::tempdir().unwrap();
        let manager = PersistenceManager::filesystem(dir.path(), 10);
        manager
            .backend()
            .write("options.toml", b"[types.1]\nquality = 'high'\n")
            .unwrap();

        assert!(manager.read_options(1).unwrap().is_none());
    }
}
