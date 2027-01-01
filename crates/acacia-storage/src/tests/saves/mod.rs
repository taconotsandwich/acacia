use std::sync::{Arc, Mutex};

use acacia_binary::Value;
use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_core::{SaveDocument, SavePayload, SaveThumbnail};

use super::*;
use crate::SaveSystem;
use crate::worker::tests::{LONG, finished};

mod golden;
mod migration;

fn data(level: &str) -> Vec<u8> {
    encode_table(&BTreeMap::from([(
        "current_level".to_owned(),
        Value::String(level.to_owned()),
    )]))
    .unwrap()
}

fn payload(data: Vec<u8>, metadata: BTreeMap<String, String>) -> SavePayload {
    SavePayload {
        data,
        data_version: 0,
        metadata,
        thumbnail: None,
    }
}

fn thumbnail() -> SaveThumbnail {
    SaveThumbnail::new(2, 1, vec![255, 0, 0, 255, 0, 0, 255, 128]).unwrap()
}

#[test]
fn save_round_trip_preserves_data_and_metadata() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    let metadata = BTreeMap::from([("character".to_owned(), "Aria".to_owned())]);

    saves
        .write_raw("slot_0", payload(data("forest_temple"), metadata.clone()))
        .unwrap();
    let document = saves.read_raw("slot_0").unwrap().unwrap();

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

    saves
        .write_raw("first", payload(data("first"), BTreeMap::new()))
        .unwrap();
    saves
        .write_raw("third", payload(data("third"), BTreeMap::new()))
        .unwrap();

    assert!(saves.exists("first").unwrap());
    assert!(!saves.exists("second").unwrap());
    assert!(saves.exists("third").unwrap());
}

#[test]
fn a_slot_is_kept_under_its_name() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 5);

    saves
        .write_raw("quick-save_2", payload(data("harbor"), BTreeMap::new()))
        .unwrap();

    assert_eq!(
        saves.backend().list_keys("saves/").unwrap(),
        vec!["saves/quick-save_2.bin".to_owned()]
    );
}

#[test]
fn list_save_slots_reports_metadata_and_thumbnail_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    let metadata = BTreeMap::from([
        ("character".to_owned(), "Aria".to_owned()),
        ("playtime_seconds".to_owned(), "12.5".to_owned()),
    ]);

    saves
        .write_raw(
            "harbor",
            SavePayload {
                data: data("harbor"),
                data_version: 3,
                metadata: metadata.clone(),
                thumbnail: Some(thumbnail()),
            },
        )
        .unwrap();
    saves
        .write_raw("autosave", payload(data("forest"), BTreeMap::new()))
        .unwrap();
    let slots = saves.list_slots().unwrap();

    let names: Vec<&str> = slots.iter().map(|slot| slot.name.as_str()).collect();
    assert_eq!(names, ["autosave", "harbor"]);
    assert_eq!(slots[1].data_version, 3);
    assert_eq!(slots[1].playtime_seconds, Some(12.5));
    assert_eq!(slots[1].thumbnail, Some(thumbnail()));
    assert_eq!(slots[1].custom_metadata, metadata);
    assert_eq!(slots[0].thumbnail, None);
}

#[test]
fn listing_skips_keys_no_slot_name_makes() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    saves.write_raw("kept", payload(data("kept"), BTreeMap::new())).unwrap();
    let document = encode_document(&saves.read_raw("kept").unwrap().unwrap()).unwrap();
    for key in ["saves/Upper.bin", "saves/notes.txt", "saves/nested/slot.bin"] {
        saves.backend().write(key, &document).unwrap();
    }

    let names: Vec<String> = saves.list_slots().unwrap().into_iter().map(|slot| slot.name).collect();
    assert_eq!(names, ["kept"]);
}

#[test]
fn an_invalid_slot_name_errors_without_touching_the_backend() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);
    let too_long = "a".repeat(acacia_core::MAX_SLOT_NAME_LEN + 1);
    for name in ["", "Slot", "slot 1", "../slot", "slot.bin", too_long.as_str()] {
        assert_eq!(
            saves.write_raw(name, payload(data("bad"), BTreeMap::new())),
            Err(PersistenceError::InvalidSlotName(name.to_owned())),
        );
        assert!(matches!(
            saves.read_raw(name),
            Err(PersistenceError::InvalidSlotName(_))
        ));
        assert!(matches!(saves.exists(name), Err(PersistenceError::InvalidSlotName(_))));
        assert!(matches!(
            saves.delete_slot(name),
            Err(PersistenceError::InvalidSlotName(_))
        ));
    }
    let longest = "a".repeat(acacia_core::MAX_SLOT_NAME_LEN);
    saves.write_raw(&longest, payload(data("ok"), BTreeMap::new())).unwrap();
    assert_eq!(saves.list_slots().unwrap().len(), 1);
}

#[test]
fn a_new_slot_past_the_limit_errors_without_writing_but_an_old_one_is_rewritten() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 2);
    saves.write_raw("first", payload(data("one"), BTreeMap::new())).unwrap();
    saves
        .write_raw("second", payload(data("two"), BTreeMap::new()))
        .unwrap();

    assert_eq!(
        saves.write_raw("third", payload(data("three"), BTreeMap::new())),
        Err(PersistenceError::SlotLimitReached { max_save_slots: 2 })
    );
    assert!(!saves.exists("third").unwrap());

    saves
        .write_raw("second", payload(data("again"), BTreeMap::new()))
        .unwrap();
    assert_eq!(saves.read_raw("second").unwrap().unwrap().data, data("again"));

    saves.delete_slot("first").unwrap();
    saves
        .write_raw("third", payload(data("three"), BTreeMap::new()))
        .unwrap();
}

#[test]
fn delete_save_removes_slot() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    saves
        .write_raw("slot_0", payload(data("level"), BTreeMap::new()))
        .unwrap();

    saves.delete_slot("slot_0").unwrap();

    assert!(!saves.exists("slot_0").unwrap());
    assert!(saves.read_raw("slot_0").unwrap().is_none());
}

#[test]
fn a_negative_data_version_is_refused_on_write_and_on_read() {
    let document = SaveDocument {
        data_version: -1,
        ..SaveDocument::default()
    };
    assert!(matches!(
        encode_document(&document),
        Err(PersistenceError::InvalidData(_))
    ));

    let mut encoded = encode_document(&SaveDocument::default()).unwrap();
    encoded[8..12].copy_from_slice(&(-1_i32).to_le_bytes());
    assert!(matches!(
        decode_document(&encoded),
        Err(PersistenceError::InvalidData(_))
    ));
}

#[test]
fn read_rejects_a_bad_thumbnail() {
    let mut encoded = encode_document(&SaveDocument {
        thumbnail: Some(thumbnail()),
        ..SaveDocument::default()
    })
    .unwrap();
    assert_eq!(decode_document(&encoded).unwrap().thumbnail, Some(thumbnail()));

    // Magic, format, data version, timestamp and an empty metadata count
    // come before the thumbnail flag.
    let flag = 24;
    assert_eq!(encoded[flag], 1);
    encoded[flag] = 2;
    assert!(matches!(
        decode_document(&encoded),
        Err(PersistenceError::InvalidData(_))
    ));

    encoded[flag] = 1;
    encoded[flag + 1..flag + 5].copy_from_slice(&0_u32.to_le_bytes());
    assert!(matches!(
        decode_document(&encoded),
        Err(PersistenceError::InvalidData(_))
    ));
}

#[test]
fn read_rejects_text_and_trailing_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 1);
    saves.backend().write("saves/slot_0.bin", b"metadata = {}\n").unwrap();
    assert!(matches!(
        saves.read_raw("slot_0"),
        Err(PersistenceError::InvalidData(_))
    ));

    let mut encoded = encode_document(&SaveDocument::default()).unwrap();
    encoded.push(0);
    saves.backend().write("saves/slot_0.bin", &encoded).unwrap();
    assert!(matches!(
        saves.read_raw("slot_0"),
        Err(PersistenceError::InvalidData(_))
    ));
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

    fn read_fields(
        &mut self,
        reader: &mut acacia_tree::TreeReader,
        table: &acacia_tree::Table,
    ) -> Result<(), acacia_tree::TreeError> {
        let mut found = 0;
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
        reader.end_table(table, found, Self::KEYS)
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
struct VersionedSave {
    level: String,
}

acacia_tree::object_codec!(VersionedSave);

impl acacia_tree::TreeObject for VersionedSave {
    const NAME: &'static str = "Test.VersionedSave";
    const KEYS: &'static [&'static str] = &["level"];
    const VERSION: i32 = 4;

    fn write_fields(
        &mut self,
        _writer: &mut acacia_tree::TreeWriter,
    ) -> Result<acacia_tree::Table, acacia_tree::TreeError> {
        Ok(acacia_tree::Table::from([(
            "level".to_owned(),
            Value::String(self.level.clone()),
        )]))
    }

    fn read_fields(
        &mut self,
        reader: &mut acacia_tree::TreeReader,
        table: &acacia_tree::Table,
    ) -> Result<(), acacia_tree::TreeError> {
        let mut found = 0;
        if let Some(Value::String(level)) = table.get("level") {
            found += 1;
            self.level = level.clone();
        }
        reader.end_table(table, found, Self::KEYS)
    }
}

#[test]
fn typed_save_write_read_and_read_or_default() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);

    assert_eq!(saves.read::<PlayerSave>("slot_0").unwrap(), None);
    assert_eq!(
        saves.read_or_default::<PlayerSave>("slot_0").unwrap(),
        PlayerSave::default()
    );

    let mut payload = PlayerSave {
        level: "crypt".to_owned(),
        score: 77,
    };
    let mut metadata = crate::SaveMetadata::default();
    metadata.custom.insert("chapter".to_owned(), "4".to_owned());
    metadata.playtime_seconds = Some(90.5);
    metadata.thumbnail = Some(thumbnail());

    saves.write("slot_0", &mut payload, Some(&metadata)).unwrap();
    let loaded = saves.read::<PlayerSave>("slot_0").unwrap().expect("a save");
    assert_eq!(loaded.data_version, 0);
    assert_eq!(loaded.data, payload);
    assert_eq!(saves.read_or_default::<PlayerSave>("slot_0").unwrap(), payload);

    let slots = saves.list_slots().unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].name, "slot_0");
    assert_eq!(slots[0].playtime_seconds, Some(90.5));
    assert_eq!(slots[0].thumbnail, Some(thumbnail()));
    assert_eq!(slots[0].custom_metadata.get("chapter").map(String::as_str), Some("4"));
}

#[test]
fn a_typed_save_records_the_version_of_its_type() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);
    let mut save = VersionedSave {
        level: "keep".to_owned(),
    };

    saves.write("versioned", &mut save, None).unwrap();

    let read = saves.read::<VersionedSave>("versioned").unwrap().expect("a save");
    assert_eq!((read.data_version, read.data), (4, save.clone()));
    assert_eq!(saves.list_slots().unwrap()[0].data_version, 4);

    saves.write_async("versioned-async", &mut save, None).unwrap();
    let read = saves.read_async::<VersionedSave>("versioned-async").unwrap();
    saves.flush(LONG).unwrap();
    assert_eq!(finished(read).unwrap().expect("a save").data_version, 4);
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
    let write = saves.write_async("slot_1", &mut payload, None).unwrap();
    let exists = saves.exists_async("slot_1").unwrap();
    let read = saves.read_async::<PlayerSave>("slot_1").unwrap();
    let read_or_default = saves.read_or_default_async::<PlayerSave>("slot_1").unwrap();
    let slots = saves.list_slots_async().unwrap();
    saves.flush(LONG).unwrap();

    finished(write).unwrap();
    assert!(finished(exists).unwrap());
    let read = finished(read).unwrap().expect("a save");
    assert_eq!(read.data, payload);
    assert_eq!(finished(read_or_default).unwrap(), payload);
    let slots = finished(slots).unwrap();
    assert_eq!(slots.len(), 1);
    assert_eq!(slots[0].name, "slot_1");

    let delete = saves.delete_slot_async("slot_1").unwrap();
    let exists = saves.exists_async("slot_1").unwrap();
    let read_or_default = saves.read_or_default_async::<PlayerSave>("slot_1").unwrap();
    saves.flush(LONG).unwrap();

    finished(delete).unwrap();
    assert!(!finished(exists).unwrap());
    assert_eq!(finished(read_or_default).unwrap(), PlayerSave::default());
}

#[test]
fn async_calls_refuse_an_invalid_slot_name_before_they_start() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 4);
    let refused = PersistenceError::InvalidSlotName("Bad".to_owned());

    assert_eq!(
        saves.write_raw_async("Bad", payload(Vec::new(), BTreeMap::new())).err(),
        Some(refused.clone())
    );
    assert_eq!(
        saves.write_async("Bad", &mut PlayerSave::default(), None).err(),
        Some(refused.clone())
    );
    assert_eq!(saves.read_raw_async("Bad").err(), Some(refused.clone()));
    assert_eq!(saves.exists_async("Bad").err(), Some(refused.clone()));
    assert_eq!(saves.delete_slot_async("Bad").err(), Some(refused));
}

#[test]
fn auto_save_validates_and_writes_when_interval_elapses() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 2);

    let invalid_slot = crate::AutoSaveConfig::new("Auto Save", || Ok(PlayerSave::default()));
    assert!(matches!(
        saves.configure_auto_save(Some(invalid_slot)),
        Err(PersistenceError::InvalidSlotName(_))
    ));

    let invalid_interval =
        crate::AutoSaveConfig::new("autosave", || Ok(PlayerSave::default())).with_interval_seconds(0.0);
    assert!(matches!(
        saves.configure_auto_save(Some(invalid_interval)),
        Err(PersistenceError::InvalidArgument(_))
    ));

    let config = crate::AutoSaveConfig::new("autosave", || {
        Ok(VersionedSave {
            level: "citadel".to_owned(),
        })
    })
    .with_interval_seconds(1.5);
    saves.configure_auto_save(Some(config)).unwrap();

    assert!(!saves.tick_auto_save(1.0).unwrap());
    assert!(!saves.exists("autosave").unwrap());

    assert!(saves.tick_auto_save(0.5).unwrap());
    saves.flush(LONG).unwrap();
    let read = saves.read::<VersionedSave>("autosave").unwrap().expect("a save");
    assert_eq!(
        (read.data_version, read.data),
        (
            4,
            VersionedSave {
                level: "citadel".to_owned(),
            }
        )
    );

    saves.configure_auto_save::<PlayerSave>(None).unwrap();
    assert!(!saves.tick_auto_save(10.0).unwrap());
}

#[test]
fn a_failed_data_factory_fails_one_auto_save_and_the_next_one_runs() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 2);
    let refused = PersistenceError::InvalidData("the world is loading".to_owned());
    let failures = Arc::new(Mutex::new(Vec::new()));
    let failed = failures.clone();
    let mut outcomes = vec![Ok(PlayerSave::default()), Err(refused.clone())];
    let config = crate::AutoSaveConfig::new("autosave", move || outcomes.pop().expect("two saves"))
        .with_interval_seconds(1.0)
        .with_on_failed(move |error| failed.lock().unwrap().push(error.clone()));
    saves.configure_auto_save(Some(config)).unwrap();

    assert_eq!(saves.tick_auto_save(1.0), Err(refused.clone()));
    assert!(!saves.exists("autosave").unwrap());
    assert!(saves.tick_auto_save(1.0).unwrap());
    saves.flush(LONG).unwrap();

    assert!(saves.exists("autosave").unwrap());
    assert_eq!(*failures.lock().unwrap(), vec![refused]);
}
