use std::collections::HashMap;

use acacia_asset::AssetKey;
use acacia_core::{AssetId, PackCompression};
use uuid::Uuid;

use crate::catalog::{Catalog, CatalogEntry, GroupDescriptor, GroupId, build_by_key};
use crate::engine::asset_error_from_binary;
use crate::error::AssetError;
use acacia_binary::binary_io;
#[cfg(any(feature = "authoring", test))]
use acacia_binary::{
    BinaryError,
    binary_io::{checked_u16_len, checked_u32_len, write_str, write_u16, write_u32, write_u64},
};

fn read_str<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a str, AssetError> {
    binary_io::read_str(bytes, pos).map_err(asset_error_from_binary)
}

fn read_u16(bytes: &[u8], pos: &mut usize) -> Result<u16, AssetError> {
    binary_io::read_u16(bytes, pos).map_err(asset_error_from_binary)
}

fn read_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, AssetError> {
    binary_io::read_u32(bytes, pos).map_err(asset_error_from_binary)
}

fn read_u64(bytes: &[u8], pos: &mut usize) -> Result<u64, AssetError> {
    binary_io::read_u64(bytes, pos).map_err(asset_error_from_binary)
}

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"ACAT";
const BINARY_CATALOG_VERSION: u32 = 0;

// ---------------------------------------------------------------------------
// Catalog-specific readers (generic primitives live in `acacia_binary::binary_io`)
// ---------------------------------------------------------------------------

fn read_asset_id(bytes: &[u8], pos: &mut usize) -> Result<AssetId, AssetError> {
    let end = *pos + 16;
    if end > bytes.len() {
        return Err(AssetError::Deserialize(
            "binary catalog: unexpected end of buffer reading asset id".to_string(),
        ));
    }
    let id_bytes: [u8; 16] = bytes[*pos..end].try_into().unwrap();
    *pos = end;
    Ok(AssetId::from_uuid(Uuid::from_bytes(id_bytes)))
}

#[cfg(any(feature = "authoring", test))]
fn compression_to_u8(c: PackCompression) -> u8 {
    c.to_tag()
}

fn compression_from_u8(v: u8) -> Result<PackCompression, AssetError> {
    PackCompression::from_tag(v)
        .ok_or_else(|| AssetError::Deserialize(format!("binary catalog: unknown compression byte: {v}")))
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Produce the binary catalog blob from `entries` and `groups`.
#[cfg(any(feature = "authoring", test))]
pub fn generate_catalog(entries: &[CatalogEntry], groups: &[GroupDescriptor]) -> Result<Vec<u8>, BinaryError> {
    BinaryCatalog::encode(entries, groups)
}

// ---------------------------------------------------------------------------
// BinaryCatalog
// ---------------------------------------------------------------------------

#[derive(Debug)]
pub struct BinaryCatalog {
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
    by_id: HashMap<AssetId, usize>,
    by_key: HashMap<String, usize>,
    by_label: HashMap<String, Vec<usize>>,
    by_group: HashMap<GroupId, usize>,
}

impl BinaryCatalog {
    /// Serialize `entries` and `groups` into the binary catalog format.
    ///
    /// Returns [`BinaryError::Length`] when a string or list is too long for its
    /// length prefix.
    #[cfg(any(feature = "authoring", test))]
    pub fn encode(entries: &[CatalogEntry], groups: &[GroupDescriptor]) -> Result<Vec<u8>, BinaryError> {
        let mut buf: Vec<u8> = Vec::new();

        buf.extend_from_slice(&MAGIC);
        write_u32(&mut buf, BINARY_CATALOG_VERSION);
        write_u32(&mut buf, checked_u32_len(entries.len(), "catalog entry count")?);

        for entry in entries {
            buf.extend_from_slice(entry.asset_id.value().as_bytes());

            write_str(&mut buf, &entry.type_name)?;
            write_u32(&mut buf, entry.content_group.0);
            write_u64(&mut buf, entry.offset);
            write_u32(&mut buf, entry.compressed_size);
            write_u32(&mut buf, entry.uncompressed_size);

            write_u16(
                &mut buf,
                checked_u16_len(entry.dependencies.len(), "catalog dependency count")?,
            );
            for dep in &entry.dependencies {
                buf.extend_from_slice(dep.value().as_bytes());
            }

            write_u16(&mut buf, checked_u16_len(entry.keys.len(), "catalog key count")?);
            for key in &entry.keys {
                write_str(&mut buf, key)?;
            }

            write_u16(&mut buf, checked_u16_len(entry.labels.len(), "catalog label count")?);
            for label in &entry.labels {
                write_str(&mut buf, label)?;
            }
        }

        write_u32(&mut buf, checked_u32_len(groups.len(), "catalog group count")?);
        for group in groups {
            write_u32(&mut buf, group.id.0);
            write_str(&mut buf, &group.file)?;
            buf.push(compression_to_u8(group.compression));
            buf.push(u8::from(group.always_loaded));
        }

        Ok(buf)
    }

    /// Parse a binary catalog from raw bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetError> {
        let mut pos = 0usize;

        if bytes.len() < 4 {
            return Err(AssetError::Deserialize("binary catalog: file too short".to_string()));
        }
        let magic: [u8; 4] = bytes[0..4].try_into().unwrap();
        pos += 4;
        if magic != MAGIC {
            return Err(AssetError::Deserialize(format!(
                "binary catalog: invalid magic {:?}, expected {:?}",
                magic, MAGIC
            )));
        }

        let version = read_u32(bytes, &mut pos)?;
        if version != BINARY_CATALOG_VERSION {
            return Err(AssetError::Deserialize(format!(
                "binary catalog: unsupported version {version}; expected {BINARY_CATALOG_VERSION}"
            )));
        }

        let entry_count = read_u32(bytes, &mut pos)? as usize;
        let mut entries: Vec<CatalogEntry> = Vec::with_capacity(entry_count);

        for _ in 0..entry_count {
            let asset_id = read_asset_id(bytes, &mut pos)?;
            let type_name = read_str(bytes, &mut pos)?.to_owned();
            let content_group = GroupId(read_u32(bytes, &mut pos)?);
            let offset = read_u64(bytes, &mut pos)?;
            let compressed_size = read_u32(bytes, &mut pos)?;
            let uncompressed_size = read_u32(bytes, &mut pos)?;

            let dep_count = read_u16(bytes, &mut pos)? as usize;
            let mut dependencies = Vec::with_capacity(dep_count);
            for _ in 0..dep_count {
                dependencies.push(read_asset_id(bytes, &mut pos)?);
            }

            let key_count = read_u16(bytes, &mut pos)? as usize;
            let mut keys = Vec::with_capacity(key_count);
            for _ in 0..key_count {
                keys.push(read_str(bytes, &mut pos)?.to_owned());
            }

            let label_count = read_u16(bytes, &mut pos)? as usize;
            let mut labels = Vec::with_capacity(label_count);
            for _ in 0..label_count {
                labels.push(read_str(bytes, &mut pos)?.to_owned());
            }

            entries.push(CatalogEntry {
                asset_id,
                type_name,
                content_group,
                offset,
                compressed_size,
                uncompressed_size,
                dependencies,
                keys,
                labels,
            });
        }

        let group_count = read_u32(bytes, &mut pos)? as usize;
        let mut groups: Vec<GroupDescriptor> = Vec::with_capacity(group_count);
        for _ in 0..group_count {
            let id = GroupId(read_u32(bytes, &mut pos)?);
            let file = read_str(bytes, &mut pos)?.to_owned();
            let compression_byte = if pos < bytes.len() {
                let b = bytes[pos];
                pos += 1;
                b
            } else {
                return Err(AssetError::Deserialize(
                    "binary catalog: truncated group descriptor".to_string(),
                ));
            };
            let compression = compression_from_u8(compression_byte)?;
            let always_loaded = match bytes.get(pos).copied() {
                Some(0) => false,
                Some(1) => true,
                Some(value) => {
                    return Err(AssetError::Deserialize(format!(
                        "binary catalog: invalid always_loaded byte: {value}"
                    )));
                }
                None => {
                    return Err(AssetError::Deserialize(
                        "binary catalog: truncated group descriptor".to_string(),
                    ));
                }
            };
            pos += 1;
            groups.push(GroupDescriptor {
                id,
                file,
                compression,
                always_loaded,
            });
        }

        if pos != bytes.len() {
            return Err(AssetError::Deserialize(format!(
                "binary catalog: {} trailing bytes",
                bytes.len() - pos
            )));
        }

        // Build lookup maps.
        let mut by_id: HashMap<AssetId, usize> = HashMap::new();
        let mut by_label: HashMap<String, Vec<usize>> = HashMap::new();

        for (i, entry) in entries.iter().enumerate() {
            if entry.type_name.trim().is_empty() {
                return Err(AssetError::Deserialize(format!(
                    "binary catalog: entry {i} has an empty type_name"
                )));
            }
            if entry.keys.is_empty() {
                return Err(AssetError::Deserialize(format!(
                    "binary catalog: entry {i} has no canonical asset key"
                )));
            }
            for key in &entry.keys {
                AssetKey::parse(key).map_err(|error| {
                    AssetError::Deserialize(format!(
                        "binary catalog: entry {i} has invalid asset key {key:?}: {error}"
                    ))
                })?;
            }
            if let Some(previous) = by_id.insert(entry.asset_id, i) {
                return Err(AssetError::Deserialize(format!(
                    "binary catalog: duplicate asset_id {} at entries {previous} and {i}",
                    entry.asset_id
                )));
            }
            for label in &entry.labels {
                by_label.entry(label.clone()).or_default().push(i);
            }
        }

        let by_key = build_by_key(&entries, |key, previous, i| {
            AssetError::Deserialize(format!(
                "binary catalog: duplicate key {key:?} at entries {previous} and {i}"
            ))
        })?;

        let mut by_group: HashMap<GroupId, usize> = HashMap::new();
        for (i, group) in groups.iter().enumerate() {
            if let Some(previous) = by_group.insert(group.id, i) {
                return Err(AssetError::Deserialize(format!(
                    "binary catalog: duplicate group id {:?} at groups {previous} and {i}",
                    group.id
                )));
            }
        }

        Ok(BinaryCatalog {
            entries,
            groups,
            by_id,
            by_key,
            by_label,
            by_group,
        })
    }
}

impl Catalog for BinaryCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.by_id.get(&id).map(|&i| &self.entries[i])
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.by_key.get(key).map(|&i| &self.entries[i])
    }

    fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry> {
        self.by_label
            .get(label)
            .map(|indices| indices.iter().map(|&i| &self.entries[i]).collect())
            .unwrap_or_default()
    }

    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        self.by_group.get(&id).map(|&i| &self.groups[i])
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/binary_catalog/mod.rs"]
mod tests;
