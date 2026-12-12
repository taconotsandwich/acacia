use super::*;
use crate::Value;
use alloc::borrow::ToOwned;
use alloc::vec;

mod golden;
mod tags;

fn round_trip(value: &Value) -> Vec<u8> {
    let bytes = encode(value).unwrap();
    let decoded = decode(&bytes).expect("decode must succeed");
    assert_eq!(&decoded, value);
    bytes
}

fn datetime(text: &str) -> Value {
    Value::Datetime(text.to_owned())
}

#[test]
fn round_trip_empty_string() {
    round_trip(&Value::String(String::new()));
}

#[test]
fn round_trip_unicode_string() {
    round_trip(&Value::String("héllo · 世界 · 🌲 café".to_string()));
}

#[test]
fn round_trip_string_larger_than_u16_ceiling() {
    let big = "a".repeat(70_000);
    assert!(big.len() > u16::MAX as usize);
    round_trip(&Value::String(big));
}

#[test]
fn round_trip_integers_including_extremes() {
    for v in [0_i64, 1, -1, 42, -42, i64::MIN, i64::MAX] {
        round_trip(&Value::Integer(v));
    }
}

#[test]
fn round_trip_negative_fractional_float() {
    round_trip(&Value::Float(-3.5));
    round_trip(&Value::Float(-0.0009765625));
}

#[test]
fn round_trip_booleans() {
    round_trip(&Value::Boolean(true));
    round_trip(&Value::Boolean(false));
}

#[test]
fn round_trip_datetimes() {
    // Offset date-time, local date, and local time forms.
    round_trip(&datetime("1979-05-27T07:32:00-08:00"));
    round_trip(&datetime("1979-05-27"));
    round_trip(&datetime("07:32:00"));
}

#[test]
fn round_trip_empty_array() {
    round_trip(&Value::Array(Vec::new()));
}

#[test]
fn round_trip_mixed_nested_array() {
    let inner = Value::Array(vec![Value::Integer(-7), Value::Boolean(true)]);
    let value = Value::Array(vec![
        Value::String("mix".to_string()),
        Value::Integer(1),
        Value::Float(2.5),
        Value::Boolean(false),
        inner,
    ]);
    round_trip(&value);
}

#[test]
fn round_trip_empty_table() {
    round_trip(&Value::Table(Table::new()));
}

#[test]
fn round_trip_nested_table() {
    let mut inner = Table::new();
    inner.insert("x".to_string(), Value::Integer(10));
    inner.insert("y".to_string(), Value::Integer(20));

    let mut table = Table::new();
    table.insert("name".to_string(), Value::String("node".to_string()));
    table.insert("enabled".to_string(), Value::Boolean(true));
    table.insert("scale".to_string(), Value::Float(1.5));
    table.insert("nested".to_string(), Value::Table(inner));
    table.insert(
        "tags".to_string(),
        Value::Array(vec![Value::String("a".to_string()), Value::String("b".to_string())]),
    );

    round_trip(&Value::Table(table));
}

#[test]
fn encode_is_deterministic_regardless_of_insertion_order() {
    let mut a = Table::new();
    a.insert("alpha".to_string(), Value::Integer(1));
    a.insert("beta".to_string(), Value::Integer(2));
    a.insert("gamma".to_string(), Value::Integer(3));

    let mut b = Table::new();
    b.insert("gamma".to_string(), Value::Integer(3));
    b.insert("alpha".to_string(), Value::Integer(1));
    b.insert("beta".to_string(), Value::Integer(2));

    assert_eq!(encode(&Value::Table(a)).unwrap(), encode(&Value::Table(b)).unwrap());
}

#[test]
fn decode_rejects_bad_magic() {
    let mut bytes = encode(&Value::Integer(1)).unwrap();
    bytes[0] = b'X';
    let err = decode(&bytes).expect_err("bad magic must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
}

#[test]
fn decode_rejects_short_buffer_for_magic() {
    let err = decode(b"AV").expect_err("short magic must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
}

#[test]
fn decode_rejects_unsupported_version() {
    let mut bytes = encode(&Value::Integer(1)).unwrap();
    // The u16 version sits directly after the 4-byte magic.
    let unsupported = FORMAT_VERSION + 1;
    bytes[4..6].copy_from_slice(&unsupported.to_le_bytes());
    let err = decode(&bytes).expect_err("bad version must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
    assert_eq!(
        err.to_string(),
        format!("binary value: unsupported version {unsupported}; expected {FORMAT_VERSION}")
    );
}

#[test]
fn decode_rejects_unknown_tag() {
    let mut bytes = header();
    bytes.push(99);
    let err = decode(&bytes).expect_err("unknown tag must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
}

#[test]
fn decode_rejects_truncated_value() {
    // A table header claiming one entry but carrying no key/value bytes.
    let mut bytes = header();
    bytes.push(TAG_TABLE);
    write_u32(&mut bytes, 1);
    let err = decode(&bytes).expect_err("truncated value must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
}

#[test]
fn decode_rejects_trailing_bytes() {
    let mut bytes = encode(&Value::Boolean(true)).unwrap();
    bytes.push(0);
    let err = decode(&bytes).expect_err("trailing bytes must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
}

#[test]
fn decode_rejects_value_nested_past_the_depth_limit() {
    // One level deeper than the decoder will follow. Built by hand rather than
    // through `encode` so the test does not itself recurse past the limit.
    let mut bytes = header();
    for _ in 0..=MAX_DEPTH + 1 {
        bytes.push(TAG_ARRAY);
        write_u32(&mut bytes, 1);
    }
    bytes.push(TAG_BOOLEAN);
    bytes.push(1);
    let err = decode(&bytes).expect_err("over-deep nesting must fail");
    assert!(matches!(err, crate::BinaryError::Deserialize(_)));
}

#[test]
fn decode_accepts_value_nested_to_the_depth_limit() {
    let mut bytes = header();
    for _ in 0..MAX_DEPTH {
        bytes.push(TAG_ARRAY);
        write_u32(&mut bytes, 1);
    }
    bytes.push(TAG_BOOLEAN);
    bytes.push(1);
    decode(&bytes).expect("nesting at the limit must decode");
}

/// A root table holding `true` under each of `keys`, in the given order.
fn table_with_keys(keys: &[&str]) -> Vec<u8> {
    let mut bytes = header();
    bytes.push(TAG_TABLE);
    write_u32(&mut bytes, u32::try_from(keys.len()).unwrap());
    for key in keys {
        write_str32(&mut bytes, key).unwrap();
        bytes.push(TAG_BOOLEAN);
        bytes.push(1);
    }
    bytes
}

#[test]
fn decode_rejects_duplicate_table_keys() {
    let err = decode(&table_with_keys(&["a", "a"])).expect_err("a repeated key must fail");
    assert_eq!(
        err.to_string(),
        "byte 18: table keys are duplicate or not strictly sorted"
    );
}

#[test]
fn decode_rejects_unsorted_table_keys() {
    let err = decode(&table_with_keys(&["b", "a"])).expect_err("unsorted keys must fail");
    assert_eq!(
        err.to_string(),
        "byte 18: table keys are duplicate or not strictly sorted"
    );
}

#[test]
fn encode_table_matches_encode_of_the_table_value_and_round_trips() {
    let mut table = Table::new();
    table.insert("speed".to_owned(), Value::Float(4.5));
    table.insert("names".to_owned(), Value::Array(vec![]));
    let bytes = encode_table(&table).unwrap();
    assert_eq!(bytes, encode(&Value::Table(table.clone())).unwrap());
    assert_eq!(decode_table(&bytes).unwrap(), table);
}

#[test]
fn decode_table_rejects_a_root_that_is_not_a_table() {
    let bytes = encode(&Value::Array(vec![])).unwrap();
    let err = decode_table(&bytes).expect_err("an array root must fail");
    assert_eq!(err.to_string(), "binary value: root value is not a table");
}
