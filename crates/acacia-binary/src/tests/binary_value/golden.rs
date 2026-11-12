//! Golden `AVAL` bytes shared with the C# `BinaryValueReader`/`BinaryValueWriter`
//! tests (`dotnet/Acacia/Engine/Tests/SerializationGoldenTests*.cs`).
//!
//! The fixtures live in `testdata/serialization/aval/` at the repository root.
//! Both suites compare against the same files, so a byte change on either side
//! shows up as a fixture diff. Regenerate with
//! `ACACIA_UPDATE_SERIALIZATION_FIXTURES=1` only when the format change is
//! intended on both sides.

use std::fs;
use std::path::PathBuf;

use super::*;
use crate::Value;
use alloc::borrow::ToOwned;
use alloc::vec;

const UPDATE_ENV: &str = "ACACIA_UPDATE_SERIALIZATION_FIXTURES";

fn fixture_path(name: &str) -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../testdata/serialization/aval")
        .join(name)
}

/// Compares `actual` with the checked-in fixture, writing it first when the
/// update variable is set, and returns the fixture bytes.
pub(super) fn assert_fixture(name: &str, actual: &[u8]) -> Vec<u8> {
    let path = fixture_path(name);
    if std::env::var(UPDATE_ENV).as_deref() == Ok("1") {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(&path, actual).unwrap();
    }
    let expected = fs::read(&path).unwrap_or_else(|error| {
        panic!(
            "missing fixture {}: {error}; run with {UPDATE_ENV}=1",
            path.display()
        )
    });
    assert_eq!(expected, actual, "{name} no longer matches its fixture");
    expected
}

pub(super) fn text(value: &str) -> Value {
    Value::String(value.to_owned())
}

pub(super) fn table(entries: Vec<(&str, Value)>) -> Value {
    Value::Table(
        entries
            .into_iter()
            .map(|(key, value)| (key.to_owned(), value))
            .collect(),
    )
}

/// The shared golden value. Every tag but datetime appears at least once;
/// datetime has its own fixture, one entry per TOML form.
fn golden_value() -> Value {
    table(vec![
        ("type", text("SerializationPin")),
        ("text", text("plain")),
        (
            "unicode",
            text("h\u{e9}llo w\u{f6}rld, \u{4e16}\u{754c}, \u{1d11e}"),
        ),
        ("cl\u{e9}", text("non-ASCII key")),
        ("empty_string", text("")),
        ("int_zero", Value::Integer(0)),
        ("int_negative", Value::Integer(-42)),
        ("int_max", Value::Integer(i64::MAX)),
        ("int_min", Value::Integer(i64::MIN)),
        ("float", Value::Float(1.5)),
        ("float_negative", Value::Float(-2.25)),
        ("float_large", Value::Float(1.0e300)),
        ("bool_true", Value::Boolean(true)),
        ("bool_false", Value::Boolean(false)),
        (
            "array",
            Value::Array(vec![
                Value::Integer(1),
                text("two"),
                Value::Float(3.5),
                Value::Boolean(true),
                Value::Array(vec![Value::Integer(10), Value::Integer(20)]),
                table(vec![("k", text("v"))]),
            ]),
        ),
        ("empty_array", Value::Array(Vec::new())),
        ("empty_table", table(Vec::new())),
        (
            "nested",
            table(vec![
                ("flag", Value::Boolean(false)),
                (
                    "inner",
                    table(vec![
                        ("depth", Value::Integer(2)),
                        ("list", Value::Array(vec![text("a"), text("b")])),
                        ("empty", table(Vec::new())),
                    ]),
                ),
            ]),
        ),
    ])
}

#[test]
fn golden_value_encodes_to_the_shared_fixture() {
    let fixture = assert_fixture("golden.aval", &encode(&golden_value()).unwrap());
    assert_eq!(&fixture[0..4], b"AVAL");
    assert_eq!(&fixture[4..6], &1u16.to_le_bytes());
    assert_eq!(fixture[6], TAG_TABLE);
}

#[test]
fn shared_fixture_decodes_to_the_golden_value() {
    let bytes = fs::read(fixture_path("golden.aval")).unwrap();
    assert_eq!(decode(&bytes).unwrap(), golden_value());
}

/// Table keys sort by their UTF-8 bytes. `\u{ff21}` (UTF-8 `EF BC A1`) and
/// `\u{1d11e}` (UTF-8 `F0 9D 84 9E`, UTF-16 `D834 DD1E`) land in opposite
/// orders under UTF-16 code-unit order. The C# writer must match this fixture
/// byte for byte.
fn key_order_value() -> Value {
    table(vec![
        ("\u{ff21}", Value::Integer(1)),
        ("\u{1d11e}", Value::Integer(2)),
    ])
}

#[test]
fn key_order_fixture_pins_utf8_byte_order() {
    let fixture = assert_fixture("key_order.rust.aval", &encode(&key_order_value()).unwrap());
    // Header (6), table tag (1), count (4), key length (4): the first key.
    assert_eq!(&fixture[15..18], "\u{ff21}".as_bytes());
    assert_eq!(decode(&fixture).unwrap(), key_order_value());
}

/// Datetimes ride as their TOML text. One entry per TOML datetime form, so the
/// C# reader is pinned against every spelling the Rust writer produces
/// (`SerializationGoldenTests.Aval_ReaderKeepsEveryRustDatetimeForm`).
fn datetime_value() -> Value {
    let datetime = |text: &str| Value::Datetime(text.to_owned());
    table(vec![
        ("offset", datetime("1979-05-27T07:32:00Z")),
        (
            "offset_fraction",
            datetime("1979-05-27T00:32:00.999999-07:00"),
        ),
        ("local", datetime("1979-05-27T07:32:00")),
        ("date", datetime("1979-05-27")),
        ("time", datetime("07:32:00")),
    ])
}

#[test]
fn datetime_fixture_pins_each_toml_form() {
    let fixture = assert_fixture("datetime.rust.aval", &encode(&datetime_value()).unwrap());
    assert_eq!(decode(&fixture).unwrap(), datetime_value());
}

/// `{ "v": [[...[]...]] }` with `arrays` nested arrays, the same value the C#
/// `NestedArrays` builds, so both writers must produce the shared fixture bytes.
fn nested(arrays: u32) -> Value {
    let mut value = Value::Array(Vec::new());
    for _ in 1..arrays {
        value = Value::Array(vec![value]);
    }
    table(vec![("v", value)])
}

#[test]
fn depth_64_fixture_decodes() {
    let fixture = assert_fixture("depth_64.aval", &encode(&nested(MAX_DEPTH)).unwrap());
    assert_eq!(decode(&fixture).unwrap(), nested(MAX_DEPTH));
}

/// The bytes of [`nested`], written without the encoder's depth limit.
fn raw_nested(arrays: u32) -> Vec<u8> {
    let mut bytes = header();
    bytes.push(TAG_TABLE);
    write_u32(&mut bytes, 1);
    write_u32(&mut bytes, 1);
    bytes.push(b'v');
    for level in 1..=arrays {
        bytes.push(TAG_ARRAY);
        write_u32(&mut bytes, u32::from(level < arrays));
    }
    bytes
}

#[test]
fn encoding_past_the_depth_limit_is_an_error() {
    let err = encode(&nested(MAX_DEPTH + 1)).expect_err("the reader would reject it");
    assert_eq!(err.to_string(), "value nesting exceeds the 64 level limit");
    let Value::Table(table) = nested(MAX_DEPTH + 1) else {
        unreachable!()
    };
    assert!(encode_table(&table).is_err());
    assert_eq!(raw_nested(MAX_DEPTH), encode(&nested(MAX_DEPTH)).unwrap());
}

#[test]
fn depth_65_fixture_is_rejected() {
    let fixture = assert_fixture("depth_65.invalid.aval", &raw_nested(MAX_DEPTH + 1));
    let err = decode(&fixture).expect_err("nesting past the limit must fail");
    // Header (6), root table tag and count (5), key `v` (5), then 64 arrays of
    // tag and count (5 each): the 65th array's tag.
    assert_eq!(
        err.to_string(),
        "byte 336: value nesting exceeds the 64 level limit"
    );
}

/// The C# writer pins these raw tables; the Rust reader must reject them at
/// the same key.
#[test]
fn csharp_key_fixtures_are_rejected() {
    for (name, message) in [
        (
            "key_duplicate.invalid.aval",
            "byte 25: table keys are duplicate or not strictly sorted",
        ),
        (
            "key_unsorted.invalid.aval",
            "byte 28: table keys are duplicate or not strictly sorted",
        ),
    ] {
        let bytes = fs::read(fixture_path(name)).unwrap();
        let err = decode(&bytes).expect_err(name);
        assert_eq!(err.to_string(), message, "{name}");
    }
}

/// Every C#-written value tree is a valid `AVAL` table to the Rust reader,
/// including the trees that are invalid only to the C# tree codecs.
#[test]
fn csharp_tree_fixtures_decode_as_tables() {
    let directory = fixture_path("tree");
    let mut names: Vec<_> = fs::read_dir(&directory)
        .unwrap()
        .map(|entry| entry.unwrap().path())
        .filter(|path| {
            path.extension()
                .is_some_and(|extension| extension == "aval")
        })
        .collect();
    names.sort();
    assert!(
        !names.is_empty(),
        "no tree fixtures in {}",
        directory.display()
    );
    for path in names {
        let bytes = fs::read(&path).unwrap();
        if let Err(error) = decode_table(&bytes) {
            panic!("{}: {error}", path.display());
        }
    }
}
