use std::collections::HashMap;

use acacia_asset::AssetKey;
use acacia_core::AssetId;
use uuid::Uuid;

use crate::catalog::{build_by_key, Catalog, CatalogEntry, Compression, GroupDescriptor, GroupId};
use crate::error::AssetError;

// ---------------------------------------------------------------------------
// Binary format constants
// ---------------------------------------------------------------------------

const MAGIC: [u8; 4] = *b"ACAT";
const BINARY_CATALOG_V1: u32 = 1;

// ---------------------------------------------------------------------------
// Helper: write/read length-prefixed strings (u16 LE length, then bytes)
// ---------------------------------------------------------------------------

fn write_str(buf: &mut Vec<u8>, s: &str) {
    let bytes = s.as_bytes();
    buf.extend_from_slice(&(bytes.len() as u16).to_le_bytes());
    buf.extend_from_slice(bytes);
}

fn read_str<'a>(bytes: &'a [u8], pos: &mut usize) -> Result<&'a str, AssetError> {
    let len = read_u16(bytes, pos)? as usize;
    let end = *pos + len;
    if end > bytes.len() {
        return Err(AssetError::Deserialize(
            "binary catalog: string extends past end of buffer".to_string(),
        ));
    }
    let s = std::str::from_utf8(&bytes[*pos..end]).map_err(|e| {
        AssetError::Deserialize(format!("binary catalog: invalid utf-8 in string: {e}"))
    })?;
    *pos = end;
    Ok(s)
}

fn write_u16(buf: &mut Vec<u8>, v: u16) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_u32(buf: &mut Vec<u8>, v: u32) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn write_u64(buf: &mut Vec<u8>, v: u64) {
    buf.extend_from_slice(&v.to_le_bytes());
}

fn read_u16(bytes: &[u8], pos: &mut usize) -> Result<u16, AssetError> {
    let end = *pos + 2;
    if end > bytes.len() {
        return Err(AssetError::Deserialize(
            "binary catalog: unexpected end of buffer reading u16".to_string(),
        ));
    }
    let v = u16::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

fn read_u32(bytes: &[u8], pos: &mut usize) -> Result<u32, AssetError> {
    let end = *pos + 4;
    if end > bytes.len() {
        return Err(AssetError::Deserialize(
            "binary catalog: unexpected end of buffer reading u32".to_string(),
        ));
    }
    let v = u32::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

fn read_u64(bytes: &[u8], pos: &mut usize) -> Result<u64, AssetError> {
    let end = *pos + 8;
    if end > bytes.len() {
        return Err(AssetError::Deserialize(
            "binary catalog: unexpected end of buffer reading u64".to_string(),
        ));
    }
    let v = u64::from_le_bytes(bytes[*pos..end].try_into().unwrap());
    *pos = end;
    Ok(v)
}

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

fn compression_to_u8(c: Compression) -> u8 {
    match c {
        Compression::None => 0,
        Compression::Lz4 => 1,
        Compression::Zstd => 2,
    }
}

fn compression_from_u8(v: u8) -> Result<Compression, AssetError> {
    match v {
        0 => Ok(Compression::None),
        1 => Ok(Compression::Lz4),
        2 => Ok(Compression::Zstd),
        _ => Err(AssetError::Deserialize(format!(
            "binary catalog: unknown compression byte: {v}"
        ))),
    }
}

// ---------------------------------------------------------------------------
// Serialise
// ---------------------------------------------------------------------------

/// Produce the binary catalog blob from `entries` and `groups`.
pub fn generate_catalog(entries: &[CatalogEntry], groups: &[GroupDescriptor]) -> Vec<u8> {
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
    pub fn encode(entries: &[CatalogEntry], groups: &[GroupDescriptor]) -> Vec<u8> {
        let mut buf: Vec<u8> = Vec::new();

        buf.extend_from_slice(&MAGIC);
        write_u32(&mut buf, BINARY_CATALOG_V1);
        write_u32(&mut buf, entries.len() as u32);

        for entry in entries {
            buf.extend_from_slice(entry.asset_id.uuid().as_bytes());

            write_str(&mut buf, &entry.type_name);
            write_u32(&mut buf, entry.content_group.0);
            write_u64(&mut buf, entry.offset);
            write_u32(&mut buf, entry.compressed_size);
            write_u32(&mut buf, entry.uncompressed_size);

            write_u16(&mut buf, entry.dependencies.len() as u16);
            for dep in &entry.dependencies {
                buf.extend_from_slice(dep.uuid().as_bytes());
            }

            write_u16(&mut buf, entry.keys.len() as u16);
            for key in &entry.keys {
                write_str(&mut buf, key);
            }

            write_u16(&mut buf, entry.labels.len() as u16);
            for label in &entry.labels {
                write_str(&mut buf, label);
            }
        }

        write_u32(&mut buf, groups.len() as u32);
        for group in groups {
            write_u32(&mut buf, group.id.0);
            write_str(&mut buf, &group.file);
            buf.push(compression_to_u8(group.compression));
            buf.push(u8::from(group.always_loaded));
        }

        buf
    }

    /// Parse a binary catalog from raw bytes.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, AssetError> {
        let mut pos = 0usize;

        if bytes.len() < 4 {
            return Err(AssetError::Deserialize(
                "binary catalog: file too short".to_string(),
            ));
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
        if version != BINARY_CATALOG_V1 {
            return Err(AssetError::Deserialize(format!(
                "binary catalog: unsupported version {version}; expected v1"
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
                    )))
                }
                None => {
                    return Err(AssetError::Deserialize(
                        "binary catalog: truncated group descriptor".to_string(),
                    ))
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
mod tests {
    use super::*;
    use crate::catalog::TomlCatalog;

    fn make_entries_and_groups() -> (Vec<CatalogEntry>, Vec<GroupDescriptor>) {
        let id1 = AssetId::new();
        let id2 = AssetId::new();

        let entries = vec![
            CatalogEntry {
                asset_id: id1,
                type_name: "Mesh".to_string(),
                content_group: GroupId(1),
                offset: 0,
                compressed_size: 1024,
                uncompressed_size: 2048,
                dependencies: vec![id2],
                keys: vec!["project://meshes/hero.mesh".to_string()],
                labels: vec!["level_1".to_string()],
            },
            CatalogEntry {
                asset_id: id2,
                type_name: "Texture".to_string(),
                content_group: GroupId(1),
                offset: 1024,
                compressed_size: 512,
                uncompressed_size: 512,
                dependencies: vec![],
                keys: vec!["project://textures/hero.png".to_string()],
                labels: vec!["level_1".to_string(), "level_2".to_string()],
            },
        ];

        let groups = vec![GroupDescriptor {
            id: GroupId(1),
            file: "group_0.bin".to_string(),
            compression: Compression::Lz4,
            always_loaded: false,
        }];

        (entries, groups)
    }

    #[test]
    fn write_read_round_trip() {
        let (entries, groups) = make_entries_and_groups();
        let bytes = BinaryCatalog::encode(&entries, &groups);
        let catalog = BinaryCatalog::from_bytes(&bytes).expect("from_bytes failed");

        assert_eq!(catalog.all_entries().len(), entries.len());
        for original in &entries {
            let found = catalog
                .resolve_id(original.asset_id)
                .expect("entry not found by id");
            assert_eq!(found.type_name, original.type_name);
            assert_eq!(found.offset, original.offset);
            assert_eq!(found.compressed_size, original.compressed_size);
            assert_eq!(found.uncompressed_size, original.uncompressed_size);
            assert_eq!(found.dependencies, original.dependencies);
            assert_eq!(found.keys, original.keys);
            assert_eq!(found.labels, original.labels);
        }
        let desc = catalog
            .group_descriptor(GroupId(1))
            .expect("group not found");
        assert_eq!(desc.file, "group_0.bin");
        assert_eq!(desc.compression, Compression::Lz4);
    }

    #[test]
    fn resolve_functions_work_after_parse() {
        let (entries, groups) = make_entries_and_groups();
        let bytes = BinaryCatalog::encode(&entries, &groups);
        let catalog = BinaryCatalog::from_bytes(&bytes).expect("from_bytes failed");

        let by_key = catalog
            .resolve_key("project://meshes/hero.mesh")
            .expect("key not found");
        assert_eq!(by_key.type_name, "Mesh");

        let by_label = catalog.resolve_label("level_1");
        assert_eq!(by_label.len(), 2);

        let by_label2 = catalog.resolve_label("level_2");
        assert_eq!(by_label2.len(), 1);
        assert_eq!(by_label2[0].type_name, "Texture");

        assert!(catalog.resolve_key("nonexistent").is_none());
        assert!(catalog.resolve_label("nonexistent").is_empty());
        assert!(catalog.resolve_id(AssetId::NIL).is_none());
    }

    #[test]
    fn wrong_magic_returns_error() {
        let mut bytes = BinaryCatalog::encode(&[], &[]);
        bytes[0] = b'X';
        let result = BinaryCatalog::from_bytes(&bytes);
        assert!(result.is_err());
        let msg = result.unwrap_err().to_string();
        assert!(msg.contains("magic"));
    }

    #[test]
    fn binary_and_toml_catalog_agree() {
        let (entries, groups) = make_entries_and_groups();

        let bytes = BinaryCatalog::encode(&entries, &groups);
        let binary = BinaryCatalog::from_bytes(&bytes).expect("from_bytes failed");

        let toml_str = {
            let mut s = String::from("schema = 1\n\n");
            for g in &groups {
                let comp = match g.compression {
                    Compression::None => "none",
                    Compression::Lz4 => "lz4",
                    Compression::Zstd => "zstd",
                };
                s.push_str(&format!(
                    "[[groups]]\nid = {}\nfile = {:?}\ncompression = {:?}\n\n",
                    g.id.0, g.file, comp
                ));
            }
            for e in &entries {
                s.push_str(&format!(
                    "[[entries]]\nasset_id = \"{}\"\ntype_name = \"{}\"\ncontent_group = {}\noffset = {}\ncompressed_size = {}\nuncompressed_size = {}\n",
                    e.asset_id,
                    e.type_name,
                    e.content_group.0,
                    e.offset,
                    e.compressed_size,
                    e.uncompressed_size,
                ));
                if !e.dependencies.is_empty() {
                    let deps: Vec<String> = e
                        .dependencies
                        .iter()
                        .map(|d| format!("\"{}\"", d))
                        .collect();
                    s.push_str(&format!("dependencies = [{}]\n", deps.join(", ")));
                }
                if !e.keys.is_empty() {
                    let ks: Vec<String> = e.keys.iter().map(|k| format!("\"{}\"", k)).collect();
                    s.push_str(&format!("keys = [{}]\n", ks.join(", ")));
                }
                if !e.labels.is_empty() {
                    let ls: Vec<String> = e.labels.iter().map(|l| format!("\"{}\"", l)).collect();
                    s.push_str(&format!("labels = [{}]\n", ls.join(", ")));
                }
                s.push('\n');
            }
            s
        };

        let toml_catalog = TomlCatalog::from_toml(&toml_str).expect("toml parse failed");

        for entry in &entries {
            let b = binary
                .resolve_id(entry.asset_id)
                .expect("binary: id not found");
            let t = toml_catalog
                .resolve_id(entry.asset_id)
                .expect("toml: id not found");
            assert_eq!(b.type_name, t.type_name);
            assert_eq!(b.offset, t.offset);
            assert_eq!(b.compressed_size, t.compressed_size);
        }

        assert_eq!(
            binary
                .resolve_key("project://meshes/hero.mesh")
                .map(|e| &e.type_name),
            toml_catalog
                .resolve_key("project://meshes/hero.mesh")
                .map(|e| &e.type_name),
        );

        assert_eq!(
            binary.resolve_label("level_1").len(),
            toml_catalog.resolve_label("level_1").len(),
        );
    }

    #[test]
    fn from_bytes_rejects_duplicate_asset_ids() {
        let (mut entries, groups) = make_entries_and_groups();
        entries[1].asset_id = entries[0].asset_id;

        let bytes = BinaryCatalog::encode(&entries, &groups);
        let err = BinaryCatalog::from_bytes(&bytes).expect_err("duplicate id should fail");

        assert!(err.to_string().contains("duplicate asset_id"));
    }

    #[test]
    fn from_bytes_rejects_duplicate_keys() {
        let (mut entries, groups) = make_entries_and_groups();
        entries[1].keys = entries[0].keys.clone();

        let bytes = BinaryCatalog::encode(&entries, &groups);
        let err = BinaryCatalog::from_bytes(&bytes).expect_err("duplicate key should fail");

        assert!(err.to_string().contains("duplicate key"));
    }

    #[test]
    fn from_bytes_rejects_duplicate_group_ids() {
        let (entries, mut groups) = make_entries_and_groups();
        groups.push(GroupDescriptor {
            id: groups[0].id,
            file: "other.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        });

        let bytes = BinaryCatalog::encode(&entries, &groups);
        let err = BinaryCatalog::from_bytes(&bytes).expect_err("duplicate group should fail");

        assert!(err.to_string().contains("duplicate group id"));
    }
}
