//! Golden `ACOP` options document bytes. The fixture lives in
//! `testdata/serialization/storage/`; regenerate it with
//! `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an intended format change.

use std::fs;
use std::path::PathBuf;

use super::*;

const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/storage/options.acop")
}

fn golden_document() -> OptionsDocument {
    OptionsDocument {
        types: BTreeMap::from([
            (
                7,
                OptionsEntry {
                    timestamp_unix_seconds: 1_700_000_000,
                    data: PersistenceFields::from([(
                        "quality".to_owned(),
                        PersistenceValue::String("high".to_owned()),
                    )]),
                },
            ),
            (
                u32::MAX,
                OptionsEntry {
                    timestamp_unix_seconds: -1,
                    data: PersistenceFields::new(),
                },
            ),
        ]),
    }
}

#[test]
fn options_document_encodes_to_its_fixture() {
    let actual = encode_document(&golden_document()).unwrap();
    let path = fixture_path();
    if std::env::var(UPDATE_ENV).as_deref() == Ok("1") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, &actual).unwrap();
    }
    let expected = fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; run with {UPDATE_ENV}=1",
            path.display()
        )
    });
    assert_eq!(expected, actual);

    // Magic, format 1, then the u32 entry count.
    assert_eq!(&expected[0..4], b"ACOP");
    assert_eq!(&expected[4..8], &1u32.to_le_bytes());
    assert_eq!(&expected[8..12], &2u32.to_le_bytes());
    assert_eq!(&expected[12..16], &7u32.to_le_bytes());
}

#[test]
fn options_fixture_decodes_to_the_golden_document() {
    let bytes = fs::read(fixture_path()).unwrap();
    assert_eq!(decode_document(&bytes).unwrap(), golden_document());
}
