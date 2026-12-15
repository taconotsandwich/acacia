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

#[derive(Clone, Debug, Default, PartialEq)]
struct PlayerSave {
    level: String,
    score: i64,
}

acacia_tree::object_codec!(PlayerSave);

impl acacia_tree::TreeObject for PlayerSave {
    const NAME: &'static str = "Test.PlayerSave";
    const KEYS: &'static [&'static str] = &["level", "score"];

    fn write_fields(
        &mut self,
        _writer: &mut acacia_tree::TreeWriter,
    ) -> Result<acacia_tree::Table, acacia_tree::TreeError> {
        Ok(acacia_tree::Table::from([
            ("level".to_owned(), Value::String(self.level.clone())),
            ("score".to_owned(), Value::Integer(self.score)),
        ]))
    }

    fn read_fields<'a>(
        &mut self,
        reader: &mut acacia_tree::TreeReader<'a>,
        table: &'a acacia_tree::Table,
        reserved: usize,
    ) -> Result<(), acacia_tree::TreeError> {
        let mut found = reserved;
        if let Some(value) = table.get("level") {
            found += 1;
            let Value::String(level) = value else {
                return Err(acacia_tree::TreeError::at_path("level", "expected string."));
            };
            self.level = level.clone();
        }
        if let Some(value) = table.get("score") {
            found += 1;
            let Value::Integer(score) = value else {
                return Err(acacia_tree::TreeError::at_path("score", "expected integer."));
            };
            self.score = *score;
        }
        reader.end_table(table, found, Self::KEYS, false)
    }
}

#[test]
fn typed_save_write_read_and_read_or_default() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);

    let missing = saves.read::<PlayerSave>(0).unwrap();
    assert!(!missing.exists);
    assert!(missing.data.is_none());
    assert_eq!(missing.schema_version, 0);
    assert_eq!(saves.read_or_default::<PlayerSave>(0).unwrap(), PlayerSave::default());

    let mut payload = PlayerSave {
        level: "crypt".to_owned(),
        score: 77,
    };
    let mut metadata = crate::SaveMetadata::default();
    metadata.insert("chapter", "4");
    metadata.playtime_seconds = Some(90.5);
    metadata.thumbnail_path = Some("thumbs/0.png".to_owned());

    saves.write(0, &mut payload, Some(&metadata)).unwrap();
    let loaded = saves.read::<PlayerSave>(0).unwrap();
    assert!(loaded.exists);
    assert_eq!(loaded.schema_version, SAVE_SCHEMA);
    assert_eq!(loaded.data, Some(payload.clone()));
    assert_eq!(saves.read_or_default::<PlayerSave>(0).unwrap(), payload);

    let slots = saves.list_slots().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].playtime_seconds, Some(90.5));
    assert_eq!(slots[0].thumbnail_path.as_deref(), Some("thumbs/0.png"));
    assert_eq!(slots[0].custom_metadata.get("chapter").map(String::as_str), Some("4"));
}

#[test]
fn async_save_operations_round_trip_and_poll() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);

    assert!(saves.get_storage_status().is_available());
    saves.register::<PlayerSave>().unwrap();
    assert_eq!(saves.persistence_registry().get_save_schemas().len(), 1);

    let mut payload = PlayerSave {
        level: "harbor".to_owned(),
        score: 123,
    };
    let write_task = saves.write_async(1, &mut payload, None).unwrap();
    write_task.wait().unwrap();

    assert!(saves.exists_async(1).unwrap().wait().unwrap());
    let read = saves.read_async::<PlayerSave>(1).unwrap().wait().unwrap();
    assert!(read.exists);
    assert_eq!(read.data, Some(payload.clone()));
    assert_eq!(
        saves.read_or_default_async::<PlayerSave>(1).unwrap().wait().unwrap(),
        payload
    );

    let slots = saves.list_slots_async().unwrap().wait().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].slot_index, 1);

    saves.delete_slot_async(1).unwrap().wait().unwrap();
    assert!(!saves.exists_async(1).unwrap().wait().unwrap());
    assert_eq!(
        saves.read_or_default_async::<PlayerSave>(1).unwrap().wait().unwrap(),
        PlayerSave::default()
    );

    let cancellable = saves.exists_async(0).unwrap();
    cancellable.cancel();
}

#[test]
fn auto_save_validates_and_writes_when_interval_elapses() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 2);

    let invalid_slot = crate::AutoSaveConfig::new(5, PlayerSave::default);
    assert!(matches!(
        saves.configure_auto_save(Some(invalid_slot)),
        Err(PersistenceError::InvalidSlot { .. })
    ));

    let mut invalid_interval = crate::AutoSaveConfig::new(0, PlayerSave::default);
    invalid_interval.interval_seconds = 0.0;
    assert!(matches!(
        saves.configure_auto_save(Some(invalid_interval)),
        Err(PersistenceError::InvalidArgument(_))
    ));

    let mut config = crate::AutoSaveConfig::new(0, || PlayerSave {
        level: "citadel".to_owned(),
        score: 55,
    });
    config.interval_seconds = 1.5;
    saves.configure_auto_save(Some(config)).unwrap();

    assert!(!saves.tick_auto_save(1.0).unwrap());
    assert!(!saves.exists(0).unwrap());

    assert!(saves.tick_auto_save(0.5).unwrap());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    while !saves.exists(0).unwrap() {
        assert!(std::time::Instant::now() < deadline, "auto-save did not finish");
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    assert_eq!(
        saves.read_or_default::<PlayerSave>(0).unwrap(),
        PlayerSave {
            level: "citadel".to_owned(),
            score: 55,
        }
    );

    saves.configure_auto_save::<PlayerSave>(None).unwrap();
    assert!(!saves.tick_auto_save(10.0).unwrap());
}
