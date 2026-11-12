//! Golden persistence field buffers shared with the C# `PersistenceCodec`
//! tests (`dotnet/Acacia/Engine/Tests/SerializationGoldenTests.Persistence.cs`).
//!
//! The fixtures live in `testdata/serialization/persistence/`:
//! - `fields.canonical.bin`: written by Rust and by C# `EncodeFieldMap`,
//!   using only the canonical kinds (Bool, Int64, Float64, String, Array,
//!   Object).
//! - `fields.managed.bin`: written by a generated C# save codec, so it holds
//!   the narrow kinds (Int32, Float32, Enum) Rust never writes.
//! - `fields.managed.canonical.bin`: Rust's re-encoding of the managed buffer,
//!   which widens every narrow kind. The C# suite decodes it back.
//!
//! Regenerate with `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only for an
//! intended format change; the C# suite authors `fields.managed.bin`.

use std::fs;
use std::path::PathBuf;

use super::*;

const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/persistence")
        .join(name)
}

fn read_fixture(name: &str) -> Vec<u8> {
    let path = fixture_path(name);
    fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; run with {UPDATE_ENV}=1",
            path.display()
        )
    })
}

fn assert_fixture(name: &str, actual: &[u8]) -> Vec<u8> {
    if std::env::var(UPDATE_ENV).as_deref() == Ok("1") {
        let path = fixture_path(name);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, actual).unwrap();
    }
    let expected = read_fixture(name);
    assert_eq!(expected, actual, "{name} no longer matches its fixture");
    expected
}

fn fields(entries: Vec<(&str, PersistenceValue)>) -> PersistenceFields {
    entries
        .into_iter()
        .map(|(name, value)| (name.to_owned(), value))
        .collect()
}

fn text(value: &str) -> PersistenceValue {
    PersistenceValue::String(value.to_owned())
}

fn canonical_fields() -> PersistenceFields {
    fields(vec![
        ("flag", PersistenceValue::Bool(true)),
        ("count", PersistenceValue::Integer(-7)),
        ("big", PersistenceValue::Integer(i64::MAX)),
        ("ratio", PersistenceValue::Float(0.25)),
        ("name", text("Ar\u{ed}a \u{4e16}\u{754c}")),
        ("empty", text("")),
        (
            "items",
            PersistenceValue::Array(vec![
                PersistenceValue::Integer(1),
                text("two"),
                PersistenceValue::Bool(false),
                PersistenceValue::Float(-1.5),
                PersistenceValue::Array(Vec::new()),
                PersistenceValue::Object(fields(vec![("x", PersistenceValue::Integer(3))])),
            ]),
        ),
        (
            "stats",
            PersistenceValue::Object(fields(vec![
                ("health", PersistenceValue::Integer(80)),
                ("xp", PersistenceValue::Float(42.25)),
                ("inner", PersistenceValue::Object(PersistenceFields::new())),
            ])),
        ),
    ])
}

/// What Rust reads from the generated C# save codec's buffer: every Int32 and
/// Float32 widened, the enum read as its name.
fn managed_fields() -> PersistenceFields {
    fields(vec![
        ("level", text("caf\u{e9} \u{4e16}\u{754c}")),
        ("lives", PersistenceValue::Integer(-3)),
        ("speed", PersistenceValue::Float(2.5)),
        ("score", PersistenceValue::Integer(i64::MAX)),
        ("ratio", PersistenceValue::Float(0.125)),
        ("hard_mode", PersistenceValue::Bool(true)),
        ("difficulty", text("Hard")),
        (
            "unlocked",
            PersistenceValue::Array(vec![
                PersistenceValue::Integer(1),
                PersistenceValue::Integer(3),
                PersistenceValue::Integer(5),
            ]),
        ),
        (
            "stats",
            PersistenceValue::Object(fields(vec![
                ("health", PersistenceValue::Integer(80)),
                ("xp", PersistenceValue::Float(42.25)),
            ])),
        ),
    ])
}

#[test]
fn canonical_fields_encode_to_the_shared_fixture() {
    assert_fixture(
        "fields.canonical.bin",
        &encode_fields(&canonical_fields()).unwrap(),
    );
}

#[test]
fn canonical_fixture_decodes_to_the_canonical_fields() {
    let bytes = read_fixture("fields.canonical.bin");
    assert_eq!(decode_fields(&bytes).unwrap(), canonical_fields());
}

#[test]
fn managed_fixture_decodes_with_widened_kinds() {
    let bytes = read_fixture("fields.managed.bin");
    assert_eq!(decode_fields(&bytes).unwrap(), managed_fields());
}

#[test]
fn managed_fixture_reencodes_to_canonical_kinds() {
    let decoded = decode_fields(&read_fixture("fields.managed.bin")).unwrap();
    let reencoded = encode_fields(&decoded).unwrap();
    assert_ne!(
        reencoded,
        read_fixture("fields.managed.bin"),
        "Rust now preserves the narrow kinds the C# codec writes"
    );
    assert_fixture("fields.managed.canonical.bin", &reencoded);
}
