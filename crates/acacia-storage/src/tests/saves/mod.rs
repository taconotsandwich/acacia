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
        Err(PersistenceError::UnsupportedSchema {
            expected: SAVE_SCHEMA,
            actual: u32::MAX,
        })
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
