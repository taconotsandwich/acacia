use std::collections::HashSet;

use acacia_core::AssetId;
use uuid::Uuid;

use crate::error::AssetRegistryError;

const ASSET_GROUP_MAGIC: [u8; 4] = *b"AGRP";
pub const ASSET_GROUP_V1: u32 = 1;
const HEADER_LEN: usize = 13;
const RECORD_HEADER_LEN: usize = 20;
const MAX_RECORDS: usize = 1_000_000;
const MAX_ENCODED_ASSET_LEN: usize = 512 * 1024 * 1024;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum AssetGroupCompressionV1 {
    None = 0,
    Lz4 = 1,
    Zstd = 2,
}

impl AssetGroupCompressionV1 {
    fn from_tag(tag: u8) -> Result<Self, AssetRegistryError> {
        match tag {
            0 => Ok(Self::None),
            1 => Ok(Self::Lz4),
            2 => Ok(Self::Zstd),
            _ => Err(format_error(format!(
                "asset group V1 has unknown compression tag {tag}"
            ))),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetGroupRecordV1 {
    pub asset_id: AssetId,
    pub offset: u64,
    pub compressed_size: u32,
    payload_start: usize,
}

#[cfg(any(feature = "authoring", test))]
#[derive(Debug)]
pub struct EncodedAssetGroupV1 {
    bytes: Vec<u8>,
    records: Vec<AssetGroupRecordV1>,
}

#[cfg(any(feature = "authoring", test))]
impl EncodedAssetGroupV1 {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn records(&self) -> &[AssetGroupRecordV1] {
        &self.records
    }
}

#[cfg(any(feature = "authoring", test))]
pub fn encode_asset_group_v1(
    compression: AssetGroupCompressionV1,
    assets: &[(AssetId, &[u8])],
) -> Result<EncodedAssetGroupV1, AssetRegistryError> {
    validate_record_count(assets.len())?;

    let mut seen_ids = HashSet::with_capacity(assets.len());
    let mut encoded_len = HEADER_LEN;
    for (asset_id, encoded_payload) in assets {
        if !seen_ids.insert(*asset_id) {
            return Err(format_error(format!(
                "asset group V1 contains duplicate asset ID {asset_id}"
            )));
        }
        validate_payload_len(*asset_id, encoded_payload.len())?;
        encoded_len = encoded_len
            .checked_add(RECORD_HEADER_LEN)
            .and_then(|len| len.checked_add(encoded_payload.len()))
            .ok_or_else(|| format_error("asset group V1 size overflows"))?;
    }

    let asset_count = u32::try_from(assets.len())
        .map_err(|_| format_error("asset group V1 record count does not fit u32"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(encoded_len)
        .map_err(|error| format_error(format!("asset group V1 allocation failed: {error}")))?;
    bytes.extend_from_slice(&ASSET_GROUP_MAGIC);
    bytes.extend_from_slice(&ASSET_GROUP_V1.to_le_bytes());
    bytes.extend_from_slice(&asset_count.to_le_bytes());
    bytes.push(compression as u8);

    let mut records = Vec::with_capacity(assets.len());
    for (asset_id, encoded_payload) in assets {
        let record_start = bytes.len();
        let offset = u64::try_from(record_start - HEADER_LEN)
            .map_err(|_| format_error("asset group V1 record offset does not fit u64"))?;
        let compressed_size = u32::try_from(encoded_payload.len())
            .map_err(|_| format_error("asset group V1 payload length does not fit u32"))?;

        bytes.extend_from_slice(asset_id.uuid().as_bytes());
        bytes.extend_from_slice(&compressed_size.to_le_bytes());
        let payload_start = bytes.len();
        bytes.extend_from_slice(encoded_payload);
        records.push(AssetGroupRecordV1 {
            asset_id: *asset_id,
            offset,
            compressed_size,
            payload_start,
        });
    }

    Ok(EncodedAssetGroupV1 { bytes, records })
}

#[derive(Debug)]
pub struct AssetGroupV1<'a> {
    bytes: &'a [u8],
    compression: AssetGroupCompressionV1,
    records: Vec<AssetGroupRecordV1>,
}

impl<'a> AssetGroupV1<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, AssetRegistryError> {
        if bytes.len() < HEADER_LEN {
            return Err(format_error("asset group V1 is shorter than its header"));
        }
        if bytes[0..4] != ASSET_GROUP_MAGIC {
            return Err(format_error("asset group V1 has invalid magic"));
        }

        let version = read_u32(bytes, 4)?;
        if version != ASSET_GROUP_V1 {
            return Err(AssetRegistryError::UnsupportedSchema {
                kind: "asset group",
                version,
                expected: ASSET_GROUP_V1,
            });
        }

        let record_count = usize::try_from(read_u32(bytes, 8)?)
            .map_err(|_| format_error("asset group V1 record count does not fit usize"))?;
        validate_record_count(record_count)?;
        let minimum_len = record_count
            .checked_mul(RECORD_HEADER_LEN)
            .and_then(|len| HEADER_LEN.checked_add(len))
            .ok_or_else(|| format_error("asset group V1 minimum size overflows"))?;
        if minimum_len > bytes.len() {
            return Err(format_error(
                "asset group V1 is too short for its declared record count",
            ));
        }
        let compression = AssetGroupCompressionV1::from_tag(bytes[12])?;
        let mut records = Vec::with_capacity(record_count);
        let mut seen_ids = HashSet::with_capacity(record_count);
        let mut cursor = HEADER_LEN;

        for index in 0..record_count {
            let record_end = cursor
                .checked_add(RECORD_HEADER_LEN)
                .ok_or_else(|| format_error("asset group V1 record header overflows"))?;
            if record_end > bytes.len() {
                return Err(format_error(format!(
                    "asset group V1 record {index} header is truncated"
                )));
            }

            let id_bytes: [u8; 16] = bytes[cursor..cursor + 16]
                .try_into()
                .map_err(|_| format_error("asset group V1 asset ID is truncated"))?;
            let asset_id = AssetId::from_uuid(Uuid::from_bytes(id_bytes));
            if !seen_ids.insert(asset_id) {
                return Err(format_error(format!(
                    "asset group V1 contains duplicate asset ID {asset_id}"
                )));
            }
            let compressed_size = read_u32(bytes, cursor + 16)?;
            validate_payload_len(asset_id, compressed_size as usize)?;
            let payload_start = record_end;
            let payload_end = payload_start
                .checked_add(compressed_size as usize)
                .ok_or_else(|| format_error("asset group V1 payload range overflows"))?;
            if payload_end > bytes.len() {
                return Err(format_error(format!(
                    "asset group V1 record {index} payload is truncated"
                )));
            }
            let offset = u64::try_from(cursor - HEADER_LEN)
                .map_err(|_| format_error("asset group V1 record offset does not fit u64"))?;
            records.push(AssetGroupRecordV1 {
                asset_id,
                offset,
                compressed_size,
                payload_start,
            });
            cursor = payload_end;
        }

        if cursor != bytes.len() {
            return Err(format_error(format!(
                "asset group V1 has {} trailing bytes",
                bytes.len() - cursor
            )));
        }

        Ok(Self {
            bytes,
            compression,
            records,
        })
    }

    pub fn compression(&self) -> AssetGroupCompressionV1 {
        self.compression
    }

    pub fn records(&self) -> &[AssetGroupRecordV1] {
        &self.records
    }

    pub fn record(&self, asset_id: AssetId) -> Option<&AssetGroupRecordV1> {
        self.records
            .iter()
            .find(|record| record.asset_id == asset_id)
    }

    pub fn encoded_asset(&self, asset_id: AssetId) -> Option<&'a [u8]> {
        let record = self.record(asset_id)?;
        let payload_end = record
            .payload_start
            .checked_add(record.compressed_size as usize)?;
        self.bytes.get(record.payload_start..payload_end)
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, AssetRegistryError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| format_error("asset group V1 integer offset overflows"))?;
    let encoded = bytes
        .get(offset..end)
        .ok_or_else(|| format_error("asset group V1 integer is truncated"))?;
    let encoded: [u8; 4] = encoded
        .try_into()
        .map_err(|_| format_error("asset group V1 integer has invalid width"))?;
    Ok(u32::from_le_bytes(encoded))
}

fn validate_record_count(count: usize) -> Result<(), AssetRegistryError> {
    if count > MAX_RECORDS {
        return Err(format_error(format!(
            "asset group V1 declares {count} records; maximum is {MAX_RECORDS}"
        )));
    }
    Ok(())
}

fn validate_payload_len(asset_id: AssetId, len: usize) -> Result<(), AssetRegistryError> {
    if len > MAX_ENCODED_ASSET_LEN {
        return Err(format_error(format!(
            "asset group V1 payload for {asset_id} is {len} bytes; maximum is {MAX_ENCODED_ASSET_LEN}"
        )));
    }
    Ok(())
}

fn format_error(message: impl Into<String>) -> AssetRegistryError {
    AssetRegistryError::Import(message.into())
}

#[cfg(test)]
mod tests {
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
        let encoded =
            encode_asset_group_v1(AssetGroupCompressionV1::None, &[(id, b"data")]).unwrap();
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
}
