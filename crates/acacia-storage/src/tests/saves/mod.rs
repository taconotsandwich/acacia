use acacia_binary::Value;
use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_core::SaveDocument;

use super::*;
use crate::SaveSystem;

mod golden;

fn data(level: &str) -> Vec<u8> {
    encode_table(&BTreeMap::from([(
        "current_level".to_owned(),
        Value::String(level.to_owned()),
    )]))
    .unwrap()
}

#[test]
fn save_round_trip_preserves_data_and_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    let metadata = BTreeMap::from([("character".to_owned(), "Aria".to_owned())]);

    saves.write_raw(0, data("forest_temple"), metadata.clone()).unwrap();
    let document = saves.read_raw(0).unwrap().unwrap();

    assert_eq!(document.metadata, metadata);
    assert_eq!(document.data, data("forest_temple"));
    assert_eq!(
        decode_table(&document.data).unwrap().get("current_level"),
        Some(&Value::String("forest_temple".to_owned()))
    );
}

#[test]
fn save_slots_are_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 5);

    saves.write_raw(0, data("first"), BTreeMap::new()).unwrap();
    saves.write_raw(2, data("third"), BTreeMap::new()).unwrap();

    assert!(saves.exists(0).unwrap());
    assert!(!saves.exists(1).unwrap());
    assert!(saves.exists(2).unwrap());
}

#[test]
fn list_save_slots_reports_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    let metadata = BTreeMap::from([
        ("character".to_owned(), "Aria".to_owned()),
        ("playtime_seconds".to_owned(), "12.5".to_owned()),
        ("thumbnail_path".to_owned(), "thumb.png".to_owned()),
    ]);

    saves.write_raw(2, data("forest"), metadata).unwrap();
    let slots = saves.list_slots().unwrap();

    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].slot_index, 2);
    assert_eq!(slots[0].playtime_seconds, Some(12.5));
    assert_eq!(slots[0].thumbnail_path.as_deref(), Some("thumb.png"));
}

#[test]
fn slot_index_out_of_range_errors_without_writing() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 1);
    let error = saves.write_raw(1, data("bad"), BTreeMap::new()).unwrap_err();

    assert!(matches!(error, PersistenceError::InvalidSlot { .. }));
    assert!(saves.list_slots().unwrap().is_empty());
}

#[test]
fn delete_save_removes_slot() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    saves.write_raw(0, data("level"), BTreeMap::new()).unwrap();

    saves.delete_slot(0).unwrap();

    assert!(!saves.exists(0).unwrap());
    assert!(saves.read_raw(0).unwrap().is_none());
}

#[test]
fn read_rejects_unsupported_save_schema() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 1);
    const UNSUPPORTED_SCHEMA: u32 = SAVE_SCHEMA + 1;
    let document = SaveDocument {
        schema_version: UNSUPPORTED_SCHEMA,
        timestamp_unix_seconds: now_unix_seconds(),
        metadata: BTreeMap::new(),
        data: data("unsupported"),
    };
    saves
        .backend()
        .write("saves/slot_0.bin", &encode_document(&document).unwrap())
        .unwrap();

    assert!(matches!(
        saves.read_raw(0),
        Err(PersistenceError::UnsupportedSchema {
            expected: SAVE_SCHEMA,
            actual: UNSUPPORTED_SCHEMA,
        })
    ));
}

#[test]
fn read_rejects_text_and_trailing_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 1);
    saves.backend().write("saves/slot_0.bin", b"metadata = {}\n").unwrap();
    assert!(matches!(saves.read_raw(0), Err(PersistenceError::InvalidData(_))));

    let document = SaveDocument {
        schema_version: SAVE_SCHEMA,
        timestamp_unix_seconds: 0,
        metadata: BTreeMap::new(),
        data: Vec::new(),
    };
    let mut encoded = encode_document(&document).unwrap();
    encoded.push(0);
    saves.backend().write("saves/slot_0.bin", &encoded).unwrap();
    assert!(matches!(saves.read_raw(0), Err(PersistenceError::InvalidData(_))));
}
