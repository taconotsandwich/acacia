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
