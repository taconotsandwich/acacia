//! Golden `ACOP` options document bytes. The fixture lives in
//! `testdata/serialization/storage/`; regenerate it with
//! `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an intended format change.

use std::fs;
use std::path::PathBuf;

use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_binary::{Table, Value};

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
                    data: encode_table(&golden_payload()).unwrap(),
                },
            ),
            (
                u64::MAX,
                OptionsEntry {
                    timestamp_unix_seconds: -1,
                    data: encode_table(&Table::new()).unwrap(),
                },
            ),
        ]),
    }
}

fn golden_payload() -> Table {
    Table::from([("quality".to_owned(), Value::String("high".to_owned()))])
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

    // Magic, format 1, the u32 entry count, then the first u64 type id.
    assert_eq!(&expected[0..4], b"ACOP");
    assert_eq!(&expected[4..8], &1u32.to_le_bytes());
    assert_eq!(&expected[8..12], &2u32.to_le_bytes());
    assert_eq!(&expected[12..20], &7u64.to_le_bytes());
}

#[test]
fn options_fixture_decodes_to_the_golden_document() {
    let bytes = fs::read(fixture_path()).unwrap();
    let document = decode_document(&bytes).unwrap();
    assert_eq!(
        decode_table(&document.types[&7].data).unwrap(),
        golden_payload()
    );
    assert_eq!(document, golden_document());
}
