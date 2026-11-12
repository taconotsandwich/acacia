//! Golden `ACOP` options document bytes. The fixture lives in
//! `testdata/serialization/storage/`; regenerate it with
//! `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an intended format change.
//! Its first entry is `testdata/serialization/persistence/options.aval`, the
//! options tree the C# suite writes (`SerializationGoldenTests.Persistence.cs`)
//! and reads back out of this document by its type id.

use std::fs;
use std::path::PathBuf;

use acacia_binary::binary_value::{decode_table, encode_table};
use acacia_binary::{Table, Value};

use super::*;

const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

// The xxh64 of `Acacia.Engine.Tests.GoldenOptions`, the C# options type id.
const GOLDEN_OPTIONS_ID: u64 = 0x4EFB_6EE5_E77A_19F0;

fn fixture_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/storage/options.acop")
}

fn payload_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/persistence/options.aval")
}

fn golden_document() -> OptionsDocument {
    OptionsDocument {
        types: BTreeMap::from([
            (
                GOLDEN_OPTIONS_ID,
                OptionsEntry {
                    timestamp_unix_seconds: 1_700_000_000,
                    data: fs::read(payload_path()).unwrap(),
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

// The C# `GoldenOptions` tree.
fn golden_payload() -> Table {
    Table::from([
        ("masterVolume".to_owned(), Value::Float(0.5)),
        ("quality".to_owned(), Value::String("ultra".to_owned())),
    ])
}

#[test]
fn options_payload_fixture_is_the_golden_tree() {
    let bytes = fs::read(payload_path()).unwrap();
    assert_eq!(decode_table(&bytes).unwrap(), golden_payload());
    assert_eq!(encode_table(&golden_payload()).unwrap(), bytes);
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
    assert_eq!(&expected[12..20], &GOLDEN_OPTIONS_ID.to_le_bytes());
}

#[test]
fn options_fixture_decodes_to_the_golden_document() {
    let bytes = fs::read(fixture_path()).unwrap();
    let document = decode_document(&bytes).unwrap();
    assert_eq!(
        decode_table(&document.types[&GOLDEN_OPTIONS_ID].data).unwrap(),
        golden_payload()
    );
    assert_eq!(document, golden_document());
}
