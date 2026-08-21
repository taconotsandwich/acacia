use super::*;

#[test]
fn compact_v1_round_trip_preserves_records_and_payloads() {
    let first = AssetId::new();
    let second = AssetId::new();
    let first_payload = b"first".as_slice();
    let second_payload = b"second".as_slice();
    let encoded = encode_asset_group_v1(
        AssetGroupCompressionV1::None,
        &[(first, first_payload), (second, second_payload)],
    )
    .unwrap();

    assert_eq!(&encoded.as_bytes()[..4], b"AGRP");
    assert_eq!(encoded.records()[0].offset, 0);
    assert_eq!(encoded.records()[1].offset, 20 + first_payload.len() as u64);

    let parsed = AssetGroupV1::from_bytes(encoded.as_bytes()).unwrap();
    assert_eq!(parsed.compression(), AssetGroupCompressionV1::None);
    assert_eq!(parsed.records(), encoded.records());
    assert_eq!(parsed.encoded_asset(first), Some(first_payload));
    assert_eq!(parsed.encoded_asset(second), Some(second_payload));
}

#[test]
fn empty_compact_v1_group_is_valid() {
    let encoded = encode_asset_group_v1(AssetGroupCompressionV1::None, &[]).unwrap();
    let parsed = AssetGroupV1::from_bytes(encoded.as_bytes()).unwrap();
    assert!(parsed.records().is_empty());
}

#[test]
fn compact_v1_rejects_truncated_payload() {
    let id = AssetId::new();
    let encoded = encode_asset_group_v1(AssetGroupCompressionV1::None, &[(id, b"data")]).unwrap();
    let truncated = &encoded.as_bytes()[..encoded.as_bytes().len() - 1];
    let error = AssetGroupV1::from_bytes(truncated).unwrap_err().to_string();
    assert!(error.contains("payload is truncated"));
}

#[test]
fn compact_v1_rejects_trailing_bytes() {
    let mut bytes = encode_asset_group_v1(AssetGroupCompressionV1::None, &[])
        .unwrap()
        .into_bytes();
    bytes.push(0);
    let error = AssetGroupV1::from_bytes(&bytes).unwrap_err().to_string();
    assert!(error.contains("trailing bytes"));
}

#[test]
fn compact_v1_rejects_duplicate_asset_ids() {
    let id = AssetId::new();
    let error = encode_asset_group_v1(
        AssetGroupCompressionV1::None,
        &[(id, b"first"), (id, b"second")],
    )
    .unwrap_err()
    .to_string();
    assert!(error.contains("duplicate asset ID"));
}
