//! Golden `ACSV` save document bytes. The fixtures live in
//! `testdata/serialization/storage/`; regenerate them with
//! `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an intended format change.
//! Their payloads are save trees the C# suite writes under
//! `testdata/serialization/persistence/` (`SerializationGoldenTests.Persistence.cs`
//! and `SerializationGoldenTests.MasterSave.cs`) and reads back out of these
//! documents.

use std::fs;
use std::path::{Path, PathBuf};

use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_binary::{Table, Value};

use super::*;

const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/serialization/storage/save.acsv")
}

fn payload_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/serialization/persistence/save.aval")
}

fn master_save_v1_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/serialization/storage/master_save_v1.acsv")
}

fn master_save_v1_payload_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../testdata/serialization/persistence/master_save_v1.aval")
}

// Writes `actual` to `path` first when the update variable is set, then
// returns the fixture after checking it matches.
fn assert_fixture(path: &Path, actual: &[u8]) -> Vec<u8> {
    if std::env::var(UPDATE_ENV).as_deref() == Ok("1") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, actual).unwrap();
    }
    let expected = fs::read(path)
        .unwrap_or_else(|error| panic!("missing fixture {}: {error}; run with {UPDATE_ENV}=1", path.display()));
    assert_eq!(expected, actual);
    expected
}

// The C# `GoldenSave`, whose type has no version, with a two-pixel thumbnail.
fn golden_document() -> SaveDocument {
    SaveDocument {
        data_version: 0,
        timestamp_unix_seconds: 1_700_000_000,
        metadata: BTreeMap::from([
            ("chapter".to_owned(), "2".to_owned()),
            ("character".to_owned(), "Ar\u{ed}a".to_owned()),
        ]),
        thumbnail: Some(SaveThumbnail::new(2, 1, vec![255, 0, 0, 255, 0, 128, 255, 64]).unwrap()),
        data: fs::read(payload_path()).unwrap(),
    }
}

fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

fn entries<const N: usize>(entries: [(&str, Value); N]) -> Table {
    entries.map(|(key, value)| (key.to_owned(), value)).into()
}

// The C# `GoldenSave` tree: an unset quaternion written as identity, a set in
// key order, and a `[Reference]` list holding one quest twice.
fn golden_payload() -> Table {
    let floats = |values: [f64; 4]| Value::Array(values.map(Value::Float).to_vec());
    entries([
        ("built", Value::Array(vec![text("forge"), text("mill")])),
        ("facing", floats([0.0, 0.0, 0.0, 1.0])),
        (
            "flags",
            Value::Table(entries([
                ("met_king", Value::Boolean(true)),
                ("saw_ending", Value::Boolean(false)),
            ])),
        ),
        ("level", text("forest")),
        ("portrait", text("6f9619ff-8b86-d011-b42d-00cf4fc964ff")),
        (
            "quests",
            Value::Array(vec![
                Value::Table(entries([
                    ("$id", Value::Integer(1)),
                    ("$type", text("Acacia.Engine.Tests.GoldenQuest")),
                    ("name", text("dragon")),
                    ("stage", Value::Integer(2)),
                ])),
                Value::Table(entries([("$ref", Value::Integer(1))])),
            ]),
        ),
        (
            "stats",
            Value::Table(entries([("health", Value::Integer(80)), ("xp", Value::Float(42.25))])),
        ),
    ])
}

#[test]
fn save_payload_fixture_is_the_golden_tree() {
    let bytes = fs::read(payload_path()).unwrap();
    assert_eq!(decode_table(&bytes).unwrap(), golden_payload());
    assert_eq!(encode_table(&golden_payload()).unwrap(), bytes);
}

#[test]
fn save_document_encodes_to_its_fixture() {
    let expected = assert_fixture(&fixture_path(), &encode_document(&golden_document()).unwrap());

    // Magic, format, data version, then the i64 timestamp and the metadata
    // count.
    assert_eq!(&expected[0..4], b"ACSV");
    assert_eq!(&expected[8..12], &0u32.to_le_bytes());
    assert_eq!(&expected[12..20], &1_700_000_000i64.to_le_bytes());
    assert_eq!(&expected[20..24], &2u32.to_le_bytes());
}

#[test]
fn save_fixture_decodes_to_the_golden_document() {
    let bytes = fs::read(fixture_path()).unwrap();
    let document = decode_document(&bytes).unwrap();
    assert_eq!(decode_table(&document.data).unwrap(), golden_payload());
    assert_eq!(document, golden_document());
}

// The application-owned version-one `MasterSave` tree, with its version
// explicitly stamped in the tree and as the slot's data version. The C# suite
// extracts and upgrades it.
fn master_save_v1_document() -> SaveDocument {
    SaveDocument {
        data_version: 1,
        timestamp_unix_seconds: 1_690_000_000,
        metadata: BTreeMap::from([("chapter".to_owned(), "1".to_owned())]),
        thumbnail: None,
        data: fs::read(master_save_v1_payload_path()).unwrap(),
    }
}

#[test]
fn master_save_v1_document_holds_the_version_one_tree() {
    let expected = assert_fixture(
        &master_save_v1_path(),
        &encode_document(&master_save_v1_document()).unwrap(),
    );

    // The data version follows the magic and the format.
    assert_eq!(&expected[8..12], &1u32.to_le_bytes());
    let document = decode_document(&expected).unwrap();
    assert_eq!(document, master_save_v1_document());
    let tree = decode_table(&document.data).unwrap();
    assert_eq!(tree.get("gold"), Some(&Value::Integer(120)));
    assert!(tree.contains_key("legacyFlags"));
    assert!(tree.contains_key("$version"));
    assert!(!tree.contains_key("coins"));
}
