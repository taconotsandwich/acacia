use acacia_core::AssetId;
use uuid::Uuid;

use crate::error::AssetRegistryError;

// ---------------------------------------------------------------------------
// GroupCompression
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum GroupCompression {
    None = 0,
    Lz4 = 1,
    Zstd = 2,
}

impl GroupCompression {
    fn from_u8(v: u8) -> Option<GroupCompression> {
        match v {
            0 => Some(GroupCompression::None),
            1 => Some(GroupCompression::Lz4),
            2 => Some(GroupCompression::Zstd),
            _ => None,
        }
    }

    fn compress(self, data: &[u8]) -> Result<Vec<u8>, AssetRegistryError> {
        match self {
            GroupCompression::None => Ok(data.to_vec()),
            GroupCompression::Lz4 => Ok(lz4_flex::compress_prepend_size(data)),
            #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
            GroupCompression::Zstd => {
                zstd::encode_all(std::io::Cursor::new(data), 3).map_err(AssetRegistryError::Io)
            }
            #[cfg(not(all(not(target_arch = "wasm32"), feature = "zstd")))]
            GroupCompression::Zstd => Err(AssetRegistryError::Import(
                "zstd compression is not enabled for this build".to_string(),
            )),
        }
    }

    fn decompress(self, data: &[u8], expected_size: usize) -> Result<Vec<u8>, AssetRegistryError> {
        match self {
            GroupCompression::None => {
                if data.len() != expected_size {
                    return Err(AssetRegistryError::Import(format!(
                        "uncompressed asset size mismatch: expected {expected_size}, got {}",
                        data.len()
                    )));
                }
                Ok(data.to_vec())
            }
            GroupCompression::Lz4 => {
                if data.len() < 4 {
                    return Err(AssetRegistryError::Import(
                        "lz4 blob missing prepended size".to_string(),
                    ));
                }
                let declared_size = u32::from_le_bytes(data[0..4].try_into().unwrap()) as usize;
                if declared_size != expected_size {
                    return Err(AssetRegistryError::Import(format!(
                        "lz4 asset size mismatch: expected {expected_size}, header declared {declared_size}"
                    )));
                }
                let mut out = reserve_zeroed(expected_size)?;
                let written = lz4_flex::block::decompress_into(&data[4..], &mut out)
                    .map_err(|e| AssetRegistryError::Import(e.to_string()))?;
                if written != expected_size {
                    return Err(AssetRegistryError::Import(format!(
                        "lz4 asset size mismatch: expected {expected_size}, decoded {written}"
                    )));
                }
                Ok(out)
            }
            #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
            GroupCompression::Zstd => {
                use std::io::Read;

                let mut decoder = zstd::stream::read::Decoder::new(std::io::Cursor::new(data))
                    .map_err(AssetRegistryError::Io)?;
                let limit = expected_size.checked_add(1).ok_or_else(|| {
                    AssetRegistryError::Import("asset size limit overflow".to_string())
                })?;
                let mut out = Vec::new();
                out.try_reserve_exact(limit).map_err(|e| {
                    AssetRegistryError::Import(format!("asset output allocation failed: {e}"))
                })?;
                let mut limited = (&mut decoder).take(limit as u64);
                limited
                    .read_to_end(&mut out)
                    .map_err(AssetRegistryError::Io)?;
                if out.len() != expected_size {
                    return Err(AssetRegistryError::Import(format!(
                        "zstd asset size mismatch: expected {expected_size}, decoded {}",
                        out.len()
                    )));
                }
                Ok(out)
            }
            #[cfg(not(all(not(target_arch = "wasm32"), feature = "zstd")))]
            GroupCompression::Zstd => Err(AssetRegistryError::Import(
                "zstd-compressed asset groups are not enabled for this build".to_string(),
            )),
        }
    }
}

fn reserve_zeroed(size: usize) -> Result<Vec<u8>, AssetRegistryError> {
    let mut out = Vec::new();
    out.try_reserve_exact(size)
        .map_err(|e| AssetRegistryError::Import(format!("asset output allocation failed: {e}")))?;
    out.resize(size, 0);
    Ok(out)
}

// ---------------------------------------------------------------------------
// Binary constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"AGRP";
const VERSION: u32 = 1;

// Header layout (on-wire, not a repr(C) struct):
//   magic:        4 bytes
//   version:      4 bytes (LE u32)
//   asset_count:  4 bytes (LE u32)
//   compression:  1 byte
//   Total:       13 bytes

const HEADER_SIZE: usize = 13;

// AssetRecord layout (on-wire):
//   asset_id:           16 bytes
//   offset:              8 bytes (LE u64)
//   compressed_size:     4 bytes (LE u32)
//   uncompressed_size:   4 bytes (LE u32)
//   Total:              32 bytes

const RECORD_SIZE: usize = 32;
const MAX_ASSET_RECORDS: usize = 1_000_000;
const MAX_ASSET_BLOB_SIZE: usize = 512 * 1024 * 1024;

// ---------------------------------------------------------------------------
// AssetRecord
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
pub struct AssetRecord {
    pub asset_id: AssetId,
    pub offset: u64,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
}

// ---------------------------------------------------------------------------
// GroupPacker
// ---------------------------------------------------------------------------

pub struct GroupPacker {
    compression: GroupCompression,
    entries: Vec<(AssetId, Vec<u8>)>,
}

impl GroupPacker {
    pub fn new(compression: GroupCompression) -> Self {
        GroupPacker {
            compression,
            entries: Vec::new(),
        }
    }

    pub fn add(&mut self, id: AssetId, data: Vec<u8>) {
        self.entries.push((id, data));
    }

    pub fn pack(&self) -> Vec<u8> {
        let asset_count = self.entries.len() as u32;

        // Compress each blob first so we know sizes and offsets.
        let mut compressed_blobs: Vec<Vec<u8>> = Vec::with_capacity(self.entries.len());
        for (_id, data) in &self.entries {
            // pack() does not return an error; compression failures fall back to
            // uncompressed data (should not happen in practice).
            let blob = self
                .compression
                .compress(data)
                .unwrap_or_else(|_| data.clone());
            compressed_blobs.push(blob);
        }

        // Calculate the data section base offset (after header + all records).
        let records_base = HEADER_SIZE + (self.entries.len() * RECORD_SIZE);

        let mut buf: Vec<u8> = Vec::new();

        // Write header.
        buf.extend_from_slice(&MAGIC);
        buf.extend_from_slice(&VERSION.to_le_bytes());
        buf.extend_from_slice(&asset_count.to_le_bytes());
        buf.push(self.compression as u8);

        // Write records, computing offsets into the data section.
        let mut data_offset: u64 = 0;
        for (i, (id, raw)) in self.entries.iter().enumerate() {
            let compressed = &compressed_blobs[i];
            let compressed_size = compressed.len() as u32;
            let uncompressed_size = raw.len() as u32;
            let file_offset = (records_base as u64) + data_offset;

            buf.extend_from_slice(id.uuid().as_bytes());
            buf.extend_from_slice(&file_offset.to_le_bytes());
            buf.extend_from_slice(&compressed_size.to_le_bytes());
            buf.extend_from_slice(&uncompressed_size.to_le_bytes());

            data_offset += compressed_size as u64;
        }

        // Write data blobs.
        for blob in &compressed_blobs {
            buf.extend_from_slice(blob);
        }

        buf
    }
}

// ---------------------------------------------------------------------------
// GroupFile
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct GroupFile {
    records: Vec<AssetRecord>,
    data: Vec<u8>,
    compression: GroupCompression,
}

impl GroupFile {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetRegistryError> {
        if bytes.len() < HEADER_SIZE {
            return Err(AssetRegistryError::Import(
                "group file too short to contain header".to_string(),
            ));
        }

        let magic: [u8; 4] = bytes[0..4].try_into().unwrap();
        if magic != MAGIC {
            return Err(AssetRegistryError::Import(format!(
                "invalid group magic: expected {:?}, got {:?}",
                MAGIC, magic
            )));
        }

        let version = u32::from_le_bytes(bytes[4..8].try_into().unwrap());
        if version != VERSION {
            return Err(AssetRegistryError::Import(format!(
                "unsupported group version: {version}"
            )));
        }

        let asset_count = u32::from_le_bytes(bytes[8..12].try_into().unwrap()) as usize;
        if asset_count > MAX_ASSET_RECORDS {
            return Err(AssetRegistryError::Import(format!(
                "group file declares too many asset records: {asset_count}"
            )));
        }
        let compression_byte = bytes[12];
        let compression = GroupCompression::from_u8(compression_byte).ok_or_else(|| {
            AssetRegistryError::Import(format!("unknown compression byte: {compression_byte}"))
        })?;

        let record_bytes = asset_count.checked_mul(RECORD_SIZE).ok_or_else(|| {
            AssetRegistryError::Import("group record table size overflow".to_string())
        })?;
        let records_end = HEADER_SIZE.checked_add(record_bytes).ok_or_else(|| {
            AssetRegistryError::Import("group record table offset overflow".to_string())
        })?;
        if bytes.len() < records_end {
            return Err(AssetRegistryError::Import(
                "group file truncated in record table".to_string(),
            ));
        }

        let mut records = Vec::with_capacity(asset_count);
        for i in 0..asset_count {
            let base = HEADER_SIZE + i * RECORD_SIZE;
            let id_bytes: [u8; 16] = bytes[base..base + 16].try_into().unwrap();
            let uuid = Uuid::from_bytes(id_bytes);
            let asset_id = AssetId::from_uuid(uuid);
            let offset = u64::from_le_bytes(bytes[base + 16..base + 24].try_into().unwrap());
            let compressed_size =
                u32::from_le_bytes(bytes[base + 24..base + 28].try_into().unwrap());
            let uncompressed_size =
                u32::from_le_bytes(bytes[base + 28..base + 32].try_into().unwrap());
            if uncompressed_size as usize > MAX_ASSET_BLOB_SIZE {
                return Err(AssetRegistryError::Import(format!(
                    "asset record {i} declares an oversized uncompressed blob"
                )));
            }
            let start = usize::try_from(offset).map_err(|_| {
                AssetRegistryError::Import(format!(
                    "asset record {i} offset does not fit this platform"
                ))
            })?;
            if start < records_end {
                return Err(AssetRegistryError::Import(format!(
                    "asset record {i} points into the group header or record table"
                )));
            }
            let end = start.checked_add(compressed_size as usize).ok_or_else(|| {
                AssetRegistryError::Import(format!("asset record {i} byte range overflows"))
            })?;
            if end > bytes.len() {
                return Err(AssetRegistryError::Import(format!(
                    "asset record {i} byte range exceeds group file length"
                )));
            }
            records.push(AssetRecord {
                asset_id,
                offset,
                compressed_size,
                uncompressed_size,
            });
        }

        Ok(GroupFile {
            records,
            data: bytes.to_vec(),
            compression,
        })
    }

    pub fn extract(&self, id: AssetId) -> Option<Vec<u8>> {
        let record = self.records.iter().find(|r| r.asset_id == id)?;
        let start = usize::try_from(record.offset).ok()?;
        let end = start.checked_add(record.compressed_size as usize)?;
        if end > self.data.len() {
            return None;
        }
        let compressed_slice = &self.data[start..end];
        self.compression
            .decompress(compressed_slice, record.uncompressed_size as usize)
            .ok()
    }

    pub fn records(&self) -> &[AssetRecord] {
        &self.records
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn make_id() -> AssetId {
        AssetId::new()
    }

    #[test]
    fn round_trip_none_compression() {
        let id = make_id();
        let data = b"hello world".to_vec();

        let mut packer = GroupPacker::new(GroupCompression::None);
        packer.add(id, data.clone());
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        let extracted = group.extract(id).expect("extract failed");
        assert_eq!(extracted, data);
    }

    #[test]
    fn round_trip_lz4_compression() {
        let id = make_id();
        let data: Vec<u8> = (0u8..=255).cycle().take(4096).collect();

        let mut packer = GroupPacker::new(GroupCompression::Lz4);
        packer.add(id, data.clone());
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        let extracted = group.extract(id).expect("extract failed");
        assert_eq!(extracted, data);
    }

    #[cfg(all(not(target_arch = "wasm32"), feature = "zstd"))]
    #[test]
    fn round_trip_zstd_compression() {
        let id = make_id();
        let data: Vec<u8> = b"zstd test data repeated "
            .iter()
            .cycle()
            .copied()
            .take(4096)
            .collect();

        let mut packer = GroupPacker::new(GroupCompression::Zstd);
        packer.add(id, data.clone());
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        let extracted = group.extract(id).expect("extract failed");
        assert_eq!(extracted, data);
    }

    #[test]
    fn from_bytes_validates_magic() {
        let mut bad = b"BADM".to_vec();
        bad.extend_from_slice(&1u32.to_le_bytes());
        bad.extend_from_slice(&0u32.to_le_bytes());
        bad.push(0);

        let result = GroupFile::from_bytes(&bad);
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("magic"));
    }

    #[test]
    fn extract_returns_none_for_unknown_id() {
        let id = make_id();
        let mut packer = GroupPacker::new(GroupCompression::None);
        packer.add(id, b"data".to_vec());
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        let unknown = make_id();
        assert!(group.extract(unknown).is_none());
    }

    #[test]
    fn multiple_assets_extract_each() {
        let ids: Vec<AssetId> = (0..5).map(|_| make_id()).collect();
        let payloads: Vec<Vec<u8>> = (0u8..5).map(|i| vec![i; (i as usize + 1) * 100]).collect();

        let mut packer = GroupPacker::new(GroupCompression::None);
        for (id, data) in ids.iter().zip(payloads.iter()) {
            packer.add(*id, data.clone());
        }
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        for (id, expected) in ids.iter().zip(payloads.iter()) {
            let got = group.extract(*id).expect("extract failed");
            assert_eq!(&got, expected);
        }
    }

    #[test]
    fn empty_group_produces_valid_file() {
        let packer = GroupPacker::new(GroupCompression::None);
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        assert_eq!(group.records().len(), 0);
    }

    #[test]
    fn from_bytes_rejects_record_range_past_end() {
        let id = make_id();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.push(GroupCompression::None as u8);
        bytes.extend_from_slice(id.uuid().as_bytes());
        bytes.extend_from_slice(&(HEADER_SIZE as u64 + RECORD_SIZE as u64).to_le_bytes());
        bytes.extend_from_slice(&10u32.to_le_bytes());
        bytes.extend_from_slice(&10u32.to_le_bytes());
        bytes.extend_from_slice(&[1, 2, 3]);

        let err = GroupFile::from_bytes(&bytes).unwrap_err().to_string();
        assert!(err.contains("exceeds group file length"));
    }

    #[test]
    fn from_bytes_rejects_record_pointing_into_header() {
        let id = make_id();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.push(GroupCompression::None as u8);
        bytes.extend_from_slice(id.uuid().as_bytes());
        bytes.extend_from_slice(&0u64.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());

        let err = GroupFile::from_bytes(&bytes).unwrap_err().to_string();
        assert!(err.contains("header or record table"));
    }

    #[test]
    fn extract_rejects_uncompressed_size_mismatch() {
        let id = make_id();
        let mut packer = GroupPacker::new(GroupCompression::None);
        packer.add(id, b"data".to_vec());
        let mut packed = packer.pack();

        // First record's uncompressed_size field.
        let size_offset = HEADER_SIZE + 16 + 8 + 4;
        packed[size_offset..size_offset + 4].copy_from_slice(&999u32.to_le_bytes());

        let group = GroupFile::from_bytes(&packed).expect("range is still valid");
        assert!(group.extract(id).is_none());
    }

    #[test]
    fn extract_rejects_lz4_prepended_size_mismatch() {
        let id = make_id();
        let mut packer = GroupPacker::new(GroupCompression::Lz4);
        packer.add(id, b"data".to_vec());
        let mut packed = packer.pack();

        let data_offset = HEADER_SIZE + RECORD_SIZE;
        packed[data_offset..data_offset + 4].copy_from_slice(&999u32.to_le_bytes());

        let group = GroupFile::from_bytes(&packed).expect("range is still valid");
        assert!(group.extract(id).is_none());
    }

    #[test]
    fn from_bytes_rejects_oversized_uncompressed_blob() {
        let id = make_id();
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&MAGIC);
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        bytes.extend_from_slice(&1u32.to_le_bytes());
        bytes.push(GroupCompression::None as u8);
        bytes.extend_from_slice(id.uuid().as_bytes());
        bytes.extend_from_slice(&(HEADER_SIZE as u64 + RECORD_SIZE as u64).to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());
        bytes.extend_from_slice(&((MAX_ASSET_BLOB_SIZE as u32) + 1).to_le_bytes());

        let err = GroupFile::from_bytes(&bytes).unwrap_err().to_string();
        assert!(err.contains("oversized"));
    }

    #[test]
    fn large_data_lz4_round_trip() {
        let id = make_id();
        // 1 MB of repeating pattern -- highly compressible.
        let data: Vec<u8> = b"ACACIA_ENGINE_TEST_PATTERN_"
            .iter()
            .cycle()
            .copied()
            .take(1024 * 1024)
            .collect();

        let mut packer = GroupPacker::new(GroupCompression::Lz4);
        packer.add(id, data.clone());
        let packed = packer.pack();

        let group = GroupFile::from_bytes(&packed).expect("from_bytes failed");
        let extracted = group.extract(id).expect("extract failed");
        assert_eq!(extracted, data);
    }

    #[test]
    fn compression_reduces_size_for_compressible_data() {
        let id = make_id();
        let data: Vec<u8> = b"AAAAAAAAAA".iter().cycle().copied().take(10_000).collect();

        let mut packer_none = GroupPacker::new(GroupCompression::None);
        packer_none.add(id, data.clone());
        let none_packed = packer_none.pack();

        let mut packer_lz4 = GroupPacker::new(GroupCompression::Lz4);
        packer_lz4.add(id, data.clone());
        let lz4_packed = packer_lz4.pack();

        assert!(
            lz4_packed.len() < none_packed.len(),
            "LZ4 pack ({}) should be smaller than uncompressed ({})",
            lz4_packed.len(),
            none_packed.len()
        );
    }
}
