use acacia_core::PackCompression;

use super::*;

#[test]
fn compact_round_trip_preserves_records_and_payloads() {
    let first = AssetId::new();
    let second = AssetId::new();
    let first_payload = b"first".as_slice();
    let second_payload = b"second".as_slice();
    let encoded = encode_asset_group(
        PackCompression::None,
        &[(first, first_payload), (second, second_payload)],
    )
    .unwrap();

    assert_eq!(&encoded.as_bytes()[..4], b"AGRP");
    assert_eq!(encoded.records()[0].offset, 0);
    assert_eq!(encoded.records()[1].offset, 20 + first_payload.len() as u64);

    let parsed = AssetGroup::from_bytes(encoded.as_bytes()).unwrap();
    assert_eq!(parsed.compression(), PackCompression::None);
    assert_eq!(parsed.records(), encoded.records());
    assert_eq!(parsed.encoded_asset(first), Some(first_payload));
    assert_eq!(parsed.encoded_asset(second), Some(second_payload));
}

#[test]
fn empty_compact_group_is_valid() {
    let encoded = encode_asset_group(PackCompression::None, &[]).unwrap();
    let parsed = AssetGroup::from_bytes(encoded.as_bytes()).unwrap();
    assert!(parsed.records().is_empty());

    let unsupported = ASSET_GROUP_VERSION + 1;
    let mut bytes = encoded.into_bytes();
    bytes[4..8].copy_from_slice(&unsupported.to_le_bytes());
    assert!(matches!(
        AssetGroup::from_bytes(&bytes),
        Err(AssetRegistryError::UnsupportedSchema { version, .. }) if version == unsupported
    ));
}

#[test]
fn compact_rejects_truncated_payload() {
    let id = AssetId::new();
    let encoded = encode_asset_group(PackCompression::None, &[(id, b"data")]).unwrap();
    let truncated = &encoded.as_bytes()[..encoded.as_bytes().len() - 1];
    let error = AssetGroup::from_bytes(truncated).unwrap_err().to_string();
    assert!(error.contains("payload is truncated"));
}

#[test]
fn compact_rejects_trailing_bytes() {
    let mut bytes = encode_asset_group(PackCompression::None, &[]).unwrap().into_bytes();
    bytes.push(0);
    let error = AssetGroup::from_bytes(&bytes).unwrap_err().to_string();
    assert!(error.contains("trailing bytes"));
}

#[test]
fn compact_rejects_duplicate_asset_ids() {
    let id = AssetId::new();
    let error = encode_asset_group(PackCompression::None, &[(id, b"first"), (id, b"second")])
        .unwrap_err()
        .to_string();
    assert!(error.contains("duplicate asset ID"));
}
