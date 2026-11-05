use serde::{Deserialize, Serialize};

use super::codec::{
    CanonicalCodecError, decode_base64, decode_document, encode_base64, encode_document,
};

#[derive(Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(deny_unknown_fields)]
struct TestRecord {
    record: String,
    sequence: u64,
    value: String,
    optional: Option<String>,
}

fn record(sequence: u64, value: &str) -> TestRecord {
    TestRecord {
        record: "test".to_owned(),
        sequence,
        value: value.to_owned(),
        optional: None,
    }
}

#[test]
fn document_encoding_is_compact_and_has_exactly_one_line_feed_per_record() {
    let encoded = encode_document(&[record(1, "alpha"), record(2, "λ\nbeta")]).unwrap();
    assert_eq!(
        encoded,
        concat!(
            "{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}\n",
            "{\"record\":\"test\",\"sequence\":2,\"value\":\"λ\\nbeta\",\"optional\":null}\n",
        )
        .as_bytes()
    );
    assert!(!encoded.ends_with(b"\n\n"));
}

#[test]
fn canonical_document_round_trips_by_exact_bytes() {
    let records = vec![record(1, "alpha"), record(2, "β")];
    let encoded = encode_document(&records).unwrap();
    assert_eq!(decode_document::<TestRecord>(&encoded).unwrap(), records);
}

#[test]
fn empty_document_is_rejected_for_encoding_and_decoding() {
    assert!(matches!(
        encode_document::<TestRecord>(&[]),
        Err(CanonicalCodecError::EmptyDocument)
    ));
    for source in [b"".as_slice(), b"\n".as_slice()] {
        assert!(matches!(
            decode_document::<TestRecord>(source),
            Err(CanonicalCodecError::EmptyDocument)
        ));
    }
}

#[test]
fn document_requires_exactly_one_final_line_feed() {
    let encoded = encode_document(&[record(1, "alpha")]).unwrap();
    assert!(matches!(
        decode_document::<TestRecord>(&encoded[..encoded.len() - 1]),
        Err(CanonicalCodecError::MissingFinalLineFeed)
    ));

    let mut doubled = encoded;
    doubled.push(b'\n');
    assert!(matches!(
        decode_document::<TestRecord>(&doubled),
        Err(CanonicalCodecError::MultipleFinalLineFeeds)
    ));
}

#[test]
fn carriage_returns_are_rejected_before_json_parsing() {
    let crlf = b"{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}\r\n";
    assert!(matches!(
        decode_document::<TestRecord>(crlf),
        Err(CanonicalCodecError::CarriageReturn { .. })
    ));

    let embedded =
        b"{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\r\",\"optional\":null}\n";
    assert!(matches!(
        decode_document::<TestRecord>(embedded),
        Err(CanonicalCodecError::CarriageReturn { .. })
    ));
}

#[test]
fn byte_order_mark_and_invalid_utf8_are_rejected() {
    let with_bom =
        b"\xef\xbb\xbf{\"record\":\"test\",\"sequence\":1,\"value\":\"x\",\"optional\":null}\n";
    assert!(matches!(
        decode_document::<TestRecord>(with_bom),
        Err(CanonicalCodecError::ByteOrderMark)
    ));

    let invalid_utf8 =
        b"{\"record\":\"test\",\"sequence\":1,\"value\":\"\xff\",\"optional\":null}\n";
    assert!(matches!(
        decode_document::<TestRecord>(invalid_utf8),
        Err(CanonicalCodecError::InvalidUtf8(_))
    ));
}

#[test]
fn leading_and_interior_blank_lines_are_rejected() {
    let leading = b"\n{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}\n";
    assert!(matches!(
        decode_document::<TestRecord>(leading),
        Err(CanonicalCodecError::BlankLine { line: 1 })
    ));

    let interior = concat!(
        "{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}\n",
        "\n",
        "{\"record\":\"test\",\"sequence\":2,\"value\":\"beta\",\"optional\":null}\n",
    );
    assert!(matches!(
        decode_document::<TestRecord>(interior.as_bytes()),
        Err(CanonicalCodecError::BlankLine { line: 2 })
    ));
}

#[test]
fn valid_but_noncanonical_json_is_rejected_by_document_identity() {
    for source in [
        "{\"record\": \"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}\n",
        "{\"sequence\":1,\"record\":\"test\",\"value\":\"alpha\",\"optional\":null}\n",
        "{\"record\":\"test\",\"sequence\":1,\"value\":\"\\u0061lpha\",\"optional\":null}\n",
        "{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null } \n",
    ] {
        assert!(matches!(
            decode_document::<TestRecord>(source.as_bytes()),
            Err(CanonicalCodecError::NonCanonicalDocument)
        ));
    }
}

#[test]
fn malformed_multiple_unknown_and_duplicate_json_fields_are_rejected() {
    let cases = [
        "{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}{}\n",
        "{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null,\"future\":1}\n",
        "{\"record\":\"test\",\"sequence\":1,\"sequence\":2,\"value\":\"alpha\",\"optional\":null}\n",
        "{\"record\":\"test\",\"sequence\":\"1\",\"value\":\"alpha\",\"optional\":null}\n",
    ];
    for source in cases {
        assert!(matches!(
            decode_document::<TestRecord>(source.as_bytes()),
            Err(CanonicalCodecError::Deserialize { line: 1, .. })
        ));
    }
}

#[test]
fn json_errors_report_the_one_based_record_line() {
    let source = concat!(
        "{\"record\":\"test\",\"sequence\":1,\"value\":\"alpha\",\"optional\":null}\n",
        "{\"record\":\"test\",\"sequence\":2,\"value\":}\n",
    );
    assert!(matches!(
        decode_document::<TestRecord>(source.as_bytes()),
        Err(CanonicalCodecError::Deserialize { line: 2, .. })
    ));
}

#[test]
fn standard_base64_round_trips_empty_padded_and_binary_inputs() {
    let cases = [
        (b"".as_slice(), ""),
        (b"f".as_slice(), "Zg=="),
        (b"fo".as_slice(), "Zm8="),
        (b"foo".as_slice(), "Zm9v"),
        ([0x00, 0xff].as_slice(), "AP8="),
    ];
    for (bytes, expected) in cases {
        assert_eq!(encode_base64(bytes), expected);
        assert_eq!(decode_base64(expected).unwrap(), bytes);
    }
}

#[test]
fn noncanonical_or_invalid_base64_is_rejected() {
    for encoded in [
        "Zg", "Zg=", "Zg===", "Z g==", "Zg==\n", "-w==", "_w==", "Zh==", "====", "Zg==AA",
    ] {
        assert!(decode_base64(encoded).is_err(), "{encoded}");
    }
}
