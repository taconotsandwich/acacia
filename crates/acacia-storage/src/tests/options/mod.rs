use acacia_binary::Value;
use acacia_binary::binary_value::encode_table;

use super::*;
use crate::SaveSystem;

mod golden;

fn options(value: &str) -> Vec<u8> {
    encode_table(&BTreeMap::from([(
        "quality".to_owned(),
        Value::String(value.to_owned()),
    )]))
    .unwrap()
}

#[test]
fn options_round_trip_preserves_type_data() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);

    saves.write_options(123, options("high")).unwrap();
    let loaded = saves.read_options(123).unwrap().unwrap();

    assert_eq!(loaded, options("high"));
}

#[test]
fn options_types_are_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);

    saves.write_options(1, options("low")).unwrap();
    saves.write_options(2, options("ultra")).unwrap();

    assert_eq!(saves.read_options(1).unwrap(), Some(options("low")));
    assert_eq!(saves.read_options(2).unwrap(), Some(options("ultra")));
}

#[test]
fn reset_options_removes_only_requested_type() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);

    saves.write_options(1, options("low")).unwrap();
    saves.write_options(2, options("ultra")).unwrap();

    saves.reset_options(1).unwrap();

    assert!(saves.read_options(1).unwrap().is_none());
    assert!(saves.read_options(2).unwrap().is_some());
}

#[test]
fn options_reject_text_and_trailing_bytes() {
    let dir = tempfile::tempdir().unwrap();
    let saves = SaveSystem::filesystem(dir.path(), 10);
    saves
        .backend()
        .write(OPTIONS_KEY, b"[types.1]\nquality = 'high'\n")
        .unwrap();
    assert!(matches!(saves.read_options(1), Err(PersistenceError::InvalidData(_))));

    let mut encoded = encode_document(&OptionsDocument::default()).unwrap();
    encoded.push(0);
    saves.backend().write(OPTIONS_KEY, &encoded).unwrap();
    assert!(matches!(saves.read_options(1), Err(PersistenceError::InvalidData(_))));
}
