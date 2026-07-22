//! Round-trip and corruption tests for the field TLV codec.

use super::*;

fn entries(pairs: Vec<(&str, AuthoredValue)>) -> Vec<(String, AuthoredValue)> {
    pairs.into_iter().map(|(k, v)| (k.to_owned(), v)).collect()
}

#[test]
fn empty_table_encodes_with_v1_header_and_zero_count() {
    let bytes = encode_fields(&[]);
    assert_eq!(bytes, [FIELD_TLV_FORMAT, 0, 0, 0, 0]);
    assert_eq!(decode_fields(&bytes).unwrap(), Vec::new());
}

#[test]
fn zero_byte_payload_is_rejected() {
    assert_eq!(decode_fields(&[]), Err(TlvError::Truncated));
}

#[test]
fn scalars_round_trip() {
    let input = entries(vec![
        ("b", AuthoredValue::Bool(true)),
        ("i", AuthoredValue::Integer(-9_000_000_000)),
        ("f", AuthoredValue::Float(2.5)),
        ("s", AuthoredValue::Str("hello".to_owned())),
        (
            "dt",
            AuthoredValue::Datetime("1979-05-27T07:32:00Z".to_owned()),
        ),
    ]);
    let bytes = encode_fields(&input);
    assert_eq!(bytes[0], FIELD_TLV_FORMAT);
    assert_eq!(decode_fields(&bytes).unwrap(), input);
}

#[test]
fn nested_arrays_and_tables_round_trip() {
    let input = entries(vec![
        (
            "v3",
            AuthoredValue::Array(vec![
                AuthoredValue::Float(1.0),
                AuthoredValue::Integer(2),
                AuthoredValue::Float(3.0),
            ]),
        ),
        (
            "nested",
            AuthoredValue::Table(vec![
                ("k".to_owned(), AuthoredValue::Str("v".to_owned())),
                (
                    "inner".to_owned(),
                    AuthoredValue::Array(vec![AuthoredValue::Bool(false)]),
                ),
            ]),
        ),
    ]);
    let bytes = encode_fields(&input);
    assert_eq!(decode_fields(&bytes).unwrap(), input);
}

#[test]
fn bad_version_is_rejected() {
    let mut bytes = encode_fields(&entries(vec![("k", AuthoredValue::Integer(1))]));
    bytes[0] = 0xEE;
    assert_eq!(
        decode_fields(&bytes),
        Err(TlvError::UnsupportedVersion(0xEE))
    );
}

#[test]
fn unknown_tag_is_rejected() {
    // version, count=1, key_len=1, 'k', tag=0x7F (unknown)
    let bytes = [FIELD_TLV_FORMAT, 1, 0, 0, 0, 1, 0, 0, 0, b'k', 0x7F];
    assert_eq!(decode_fields(&bytes), Err(TlvError::UnknownTag(0x7F)));
}

#[test]
fn truncated_payload_is_rejected() {
    let bytes = encode_fields(&entries(vec![("s", AuthoredValue::Str("abc".to_owned()))]));
    // Drop the last byte of the string body.
    let truncated = &bytes[..bytes.len() - 1];
    assert_eq!(decode_fields(truncated), Err(TlvError::Truncated));
}

#[test]
fn trailing_bytes_are_rejected() {
    let mut bytes = encode_fields(&entries(vec![("k", AuthoredValue::Bool(true))]));
    bytes.push(0x00);
    assert_eq!(decode_fields(&bytes), Err(TlvError::TrailingBytes));
}

#[test]
fn toml_bridge_round_trips_every_variant() {
    let text = r#"
        flag = true
        count = 7
        ratio = 1.5
        label = "knob"
        when = 1979-05-27T07:32:00Z
        vec = [1.0, 2.0, 3.0]

        [nested]
        a = 1
        b = "two"
    "#;
    let table: acacia_binary::Table = toml::from_str(text).expect("valid TOML");
    let bytes = encode_value_table(&table);
    let restored = decode_value_table(&bytes).expect("valid TLV");
    assert_eq!(restored, table);
}

#[test]
fn toml_bridge_empty_table_keeps_v1_header() {
    let bytes = encode_value_table(&acacia_binary::Table::new());
    assert_eq!(bytes, [FIELD_TLV_FORMAT, 0, 0, 0, 0]);
    assert!(decode_value_table(&bytes).unwrap().is_empty());
}
