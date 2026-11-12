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

/// The shared golden value. Every tag the C# reader accepts appears at least
/// once; datetime has its own fixture because the C# reader rejects it.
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
    let fixture = assert_fixture("golden.aval", &encode(&golden_value()));
    assert_eq!(&fixture[0..4], b"AVAL");
    assert_eq!(&fixture[4..6], &1u16.to_le_bytes());
    assert_eq!(fixture[6], TAG_TABLE);
}

#[test]
fn shared_fixture_decodes_to_the_golden_value() {
    let bytes = fs::read(fixture_path("golden.aval")).unwrap();
    assert_eq!(decode(&bytes).unwrap(), golden_value());
}

/// Rust sorts table keys by UTF-8 bytes; the C# writer sorts them by UTF-16
/// code units. `\u{ff21}` (UTF-8 `EF BC A1`) and `\u{1d11e}` (UTF-8
/// `F0 9D 84 9E`, UTF-16 `D834 DD1E`) land in opposite orders. This pins the
/// Rust order; the C# suite pins its own order in `key_order.csharp.aval`.
fn key_order_value() -> Value {
    table(vec![
        ("\u{ff21}", Value::Integer(1)),
        ("\u{1d11e}", Value::Integer(2)),
    ])
}

#[test]
fn key_order_fixture_pins_utf8_byte_order() {
    let fixture = assert_fixture("key_order.rust.aval", &encode(&key_order_value()));
    // Header (6), table tag (1), count (4), key length (4): the first key.
    assert_eq!(&fixture[15..18], "\u{ff21}".as_bytes());
    assert_eq!(decode(&fixture).unwrap(), key_order_value());
}

#[test]
fn csharp_key_order_fixture_decodes_but_fails_strict_keys() {
    let bytes = fs::read(fixture_path("key_order.csharp.aval")).unwrap();
    assert_eq!(decode(&bytes).unwrap(), key_order_value());

    let mut position = 6;
    let strict = ValueDecode {
        entries: None,
        strict_keys: true,
    }
    .decode(&bytes, &mut position);
    assert!(
        strict.is_err(),
        "strict key order accepted the C# writer's UTF-16 key order"
    );
}
