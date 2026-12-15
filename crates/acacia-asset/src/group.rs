use alloc::format;
use alloc::string::String;
use alloc::vec::Vec;

use acacia_core::__private::collections::HashSet;
use acacia_core::{AssetId, PackCompression};
use uuid::Uuid;

use crate::error::AssetRegistryError;

const ASSET_GROUP_MAGIC: [u8; 4] = *b"AGRP";
pub const ASSET_GROUP_VERSION: u32 = 0;
const HEADER_LEN: usize = 13;
const RECORD_HEADER_LEN: usize = 20;
const MAX_RECORDS: usize = 1_000_000;
const MAX_ENCODED_ASSET_LEN: usize = 512 * 1024 * 1024;

fn compression_from_tag(tag: u8) -> Result<PackCompression, AssetRegistryError> {
    PackCompression::from_tag(tag).ok_or_else(|| format_error(format!("asset group has unknown compression tag {tag}")))
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AssetGroupRecord {
    pub asset_id: AssetId,
    pub offset: u64,
    pub compressed_size: u32,
    payload_start: usize,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
#[derive(Debug)]
pub struct EncodedAssetGroup {
    bytes: Vec<u8>,
    records: Vec<AssetGroupRecord>,
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
impl EncodedAssetGroup {
    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    pub fn records(&self) -> &[AssetGroupRecord] {
        &self.records
    }
}

#[cfg(any(feature = "authoring", all(test, feature = "std")))]
pub fn encode_asset_group(
    compression: PackCompression,
    assets: &[(AssetId, &[u8])],
) -> Result<EncodedAssetGroup, AssetRegistryError> {
    validate_record_count(assets.len())?;

    let mut seen_ids = HashSet::with_capacity(assets.len());
    let mut encoded_len = HEADER_LEN;
    for (asset_id, encoded_payload) in assets {
        if !seen_ids.insert(*asset_id) {
            return Err(format_error(format!(
                "asset group contains duplicate asset ID {asset_id}"
            )));
        }
        validate_payload_len(*asset_id, encoded_payload.len())?;
        encoded_len = encoded_len
            .checked_add(RECORD_HEADER_LEN)
            .and_then(|len| len.checked_add(encoded_payload.len()))
            .ok_or_else(|| format_error("asset group size overflows"))?;
    }

    let asset_count =
        u32::try_from(assets.len()).map_err(|_| format_error("asset group record count does not fit u32"))?;
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(encoded_len)
        .map_err(|error| format_error(format!("asset group allocation failed: {error}")))?;
    bytes.extend_from_slice(&ASSET_GROUP_MAGIC);
    bytes.extend_from_slice(&ASSET_GROUP_VERSION.to_le_bytes());
    bytes.extend_from_slice(&asset_count.to_le_bytes());
    bytes.push(compression as u8);

    let mut records = Vec::with_capacity(assets.len());
    for (asset_id, encoded_payload) in assets {
        let record_start = bytes.len();
        let offset = u64::try_from(record_start - HEADER_LEN)
            .map_err(|_| format_error("asset group record offset does not fit u64"))?;
        let compressed_size = u32::try_from(encoded_payload.len())
            .map_err(|_| format_error("asset group payload length does not fit u32"))?;

        bytes.extend_from_slice(asset_id.value().as_bytes());
        bytes.extend_from_slice(&compressed_size.to_le_bytes());
        let payload_start = bytes.len();
        bytes.extend_from_slice(encoded_payload);
        records.push(AssetGroupRecord {
            asset_id: *asset_id,
            offset,
            compressed_size,
            payload_start,
        });
    }

    Ok(EncodedAssetGroup { bytes, records })
}

#[derive(Debug)]
pub struct AssetGroup<'a> {
    bytes: &'a [u8],
    compression: PackCompression,
    records: Vec<AssetGroupRecord>,
}

impl<'a> AssetGroup<'a> {
    pub fn from_bytes(bytes: &'a [u8]) -> Result<Self, AssetRegistryError> {
        if bytes.len() < HEADER_LEN {
            return Err(format_error("asset group is shorter than its header"));
        }
        if bytes[0..4] != ASSET_GROUP_MAGIC {
            return Err(format_error("asset group has invalid magic"));
        }

        let version = read_u32(bytes, 4)?;
        if version != ASSET_GROUP_VERSION {
            return Err(AssetRegistryError::UnsupportedSchema {
                kind: "asset group",
                version,
                expected: ASSET_GROUP_VERSION,
            });
        }

        let record_count = usize::try_from(read_u32(bytes, 8)?)
            .map_err(|_| format_error("asset group record count does not fit usize"))?;
        validate_record_count(record_count)?;
        let minimum_len = record_count
            .checked_mul(RECORD_HEADER_LEN)
            .and_then(|len| HEADER_LEN.checked_add(len))
            .ok_or_else(|| format_error("asset group minimum size overflows"))?;
        if minimum_len > bytes.len() {
            return Err(format_error("asset group is too short for its declared record count"));
        }
        let compression = compression_from_tag(bytes[12])?;
        let mut records = Vec::with_capacity(record_count);
        let mut seen_ids = HashSet::with_capacity(record_count);
        let mut cursor = HEADER_LEN;

        for index in 0..record_count {
            let record_end = cursor
                .checked_add(RECORD_HEADER_LEN)
                .ok_or_else(|| format_error("asset group record header overflows"))?;
            if record_end > bytes.len() {
                return Err(format_error(format!("asset group record {index} header is truncated")));
            }

            let id_bytes: [u8; 16] = bytes[cursor..cursor + 16]
                .try_into()
                .map_err(|_| format_error("asset group asset ID is truncated"))?;
            let asset_id = AssetId::from_uuid(Uuid::from_bytes(id_bytes));
            if !seen_ids.insert(asset_id) {
                return Err(format_error(format!(
                    "asset group contains duplicate asset ID {asset_id}"
                )));
            }
            let compressed_size = read_u32(bytes, cursor + 16)?;
            validate_payload_len(asset_id, compressed_size as usize)?;
            let payload_start = record_end;
            let payload_end = payload_start
                .checked_add(compressed_size as usize)
                .ok_or_else(|| format_error("asset group payload range overflows"))?;
            if payload_end > bytes.len() {
                return Err(format_error(format!("asset group record {index} payload is truncated")));
            }
            let offset = u64::try_from(cursor - HEADER_LEN)
                .map_err(|_| format_error("asset group record offset does not fit u64"))?;
            records.push(AssetGroupRecord {
                asset_id,
                offset,
                compressed_size,
                payload_start,
            });
            cursor = payload_end;
        }

        if cursor != bytes.len() {
            return Err(format_error(format!(
                "asset group has {} trailing bytes",
                bytes.len() - cursor
            )));
        }

        Ok(Self {
            bytes,
            compression,
            records,
        })
    }

    pub fn compression(&self) -> PackCompression {
        self.compression
    }

    pub fn records(&self) -> &[AssetGroupRecord] {
        &self.records
    }

    pub fn record(&self, asset_id: AssetId) -> Option<&AssetGroupRecord> {
        self.records.iter().find(|record| record.asset_id == asset_id)
    }

    pub fn encoded_asset(&self, asset_id: AssetId) -> Option<&'a [u8]> {
        let record = self.record(asset_id)?;
        let payload_end = record.payload_start.checked_add(record.compressed_size as usize)?;
        self.bytes.get(record.payload_start..payload_end)
    }
}

fn read_u32(bytes: &[u8], offset: usize) -> Result<u32, AssetRegistryError> {
    let end = offset
        .checked_add(4)
        .ok_or_else(|| format_error("asset group integer offset overflows"))?;
    let encoded = bytes
        .get(offset..end)
        .ok_or_else(|| format_error("asset group integer is truncated"))?;
    let encoded: [u8; 4] = encoded
        .try_into()
        .map_err(|_| format_error("asset group integer has invalid width"))?;
    Ok(u32::from_le_bytes(encoded))
}

fn validate_record_count(count: usize) -> Result<(), AssetRegistryError> {
    if count > MAX_RECORDS {
        return Err(format_error(format!(
            "asset group declares {count} records; maximum is {MAX_RECORDS}"
        )));
    }
    Ok(())
}

fn validate_payload_len(asset_id: AssetId, len: usize) -> Result<(), AssetRegistryError> {
    if len > MAX_ENCODED_ASSET_LEN {
        return Err(format_error(format!(
            "asset group payload for {asset_id} is {len} bytes; maximum is {MAX_ENCODED_ASSET_LEN}"
        )));
    }
    Ok(())
}

fn format_error(message: impl Into<String>) -> AssetRegistryError {
    AssetRegistryError::Import(message.into())
}

#[cfg(all(test, feature = "std"))]
#[path = "tests/group/mod.rs"]
mod tests;
