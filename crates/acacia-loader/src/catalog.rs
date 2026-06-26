use std::collections::HashMap;

use acacia_core::AssetId;
use serde::de::Error as _;
use serde::{Deserialize, Serialize};

// ---------------------------------------------------------------------------
// Compression
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Compression {
    None,
    Lz4,
    Zstd,
}

// ---------------------------------------------------------------------------
// GroupId
// ---------------------------------------------------------------------------

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct GroupId(pub u32);

// ---------------------------------------------------------------------------
// GroupDescriptor
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GroupDescriptor {
    pub id: GroupId,
    pub file: String,
    pub compression: Compression,
    #[serde(default)]
    pub always_loaded: bool,
}

// ---------------------------------------------------------------------------
// Key normalization
// ---------------------------------------------------------------------------

/// Normalize a catalog-key query (or stored key) to its project-relative form
/// by stripping a leading `project://assets/`, `assets://`, or `assets/`
/// prefix and any leading slashes.
///
/// Returns `None` when the input has no such prefix or when stripping leaves
/// an empty string. This single implementation is shared by the catalog
/// builders (which insert the normalized form as a lookup alias) and by
/// `AssetServer::resolve_catalog_key` (which uses it as a query fallback).
pub(crate) fn project_relative_catalog_key(key: &str) -> Option<String> {
    let stripped = key
        .strip_prefix("project://assets/")
        .or_else(|| key.strip_prefix("assets://"))
        .or_else(|| key.strip_prefix("assets/"))?;
    let stripped = stripped.trim_start_matches('/');
    if stripped.is_empty() {
        None
    } else {
        Some(stripped.to_string())
    }
}

/// Build the `by_key` lookup map for a slice of entries.
///
/// Primary (verbatim) keys are inserted first across all entries with strict
/// duplicate detection — duplicate primary keys are an error. Only after every
/// primary key is registered are the project-relative normalized aliases added
/// with a non-erroring, first-wins insert.
///
/// This ordering guarantees aliases never trigger the duplicate-key error path
/// and never shadow a real primary key: a verbatim key always wins over an
/// alias pointing elsewhere, and alias-vs-alias collisions are silently
/// ignored. The result makes `resolve_key` prefix-insensitive (both
/// `project://assets/foo` and `foo` resolve) without changing the catalog's
/// serialized format.
pub(crate) fn build_by_key<E>(
    entries: &[CatalogEntry],
    duplicate_err: impl Fn(&str, usize, usize) -> E,
) -> Result<HashMap<String, usize>, E> {
    let mut by_key = HashMap::new();
    for (i, entry) in entries.iter().enumerate() {
        for key in &entry.keys {
            if let Some(previous) = by_key.insert(key.clone(), i) {
                return Err(duplicate_err(key, previous, i));
            }
        }
    }
    for (i, entry) in entries.iter().enumerate() {
        for key in &entry.keys {
            if let Some(alias) = project_relative_catalog_key(key) {
                if alias != *key {
                    by_key.entry(alias).or_insert(i);
                }
            }
        }
    }
    Ok(by_key)
}

// ---------------------------------------------------------------------------
// CatalogEntry
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CatalogEntry {
    pub asset_id: AssetId,
    pub type_name: String,
    pub content_group: GroupId,
    pub offset: u64,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    #[serde(default)]
    pub dependencies: Vec<AssetId>,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub labels: Vec<String>,
}

// ---------------------------------------------------------------------------
// Catalog trait
// ---------------------------------------------------------------------------

/// Runtime catalog that resolves asset identifiers to their physical locations.
pub trait Catalog: Send + Sync {
    /// Look up an entry by its `AssetId`.
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry>;

    /// Look up an entry by a unique key string (e.g. "textures/hero.png").
    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry>;

    /// Look up all entries with a given label (e.g. "level_1").
    fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry>;

    /// Get the group descriptor for a given group ID.
    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor>;

    /// Return all entries in this catalog.
    fn all_entries(&self) -> &[CatalogEntry];
}

// ---------------------------------------------------------------------------
// TomlCatalog
// ---------------------------------------------------------------------------

#[derive(Debug, Serialize, Deserialize)]
struct TomlCatalogFile {
    #[serde(default)]
    groups: Vec<GroupDescriptor>,
    #[serde(default)]
    entries: Vec<CatalogEntry>,
}

/// A debug-format catalog backed by TOML. Suitable for development builds.
pub struct TomlCatalog {
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
    by_id: HashMap<AssetId, usize>,
    by_key: HashMap<String, usize>,
    by_label: HashMap<String, Vec<usize>>,
    by_group: HashMap<GroupId, usize>,
}

impl TomlCatalog {
    /// Parse a `TomlCatalog` from a TOML string.
    pub fn from_toml(s: &str) -> Result<TomlCatalog, toml::de::Error> {
        let file: TomlCatalogFile = toml::from_str(s)?;
        Self::from_parts(file.entries, file.groups)
    }

    fn from_parts(
        entries: Vec<CatalogEntry>,
        groups: Vec<GroupDescriptor>,
    ) -> Result<TomlCatalog, toml::de::Error> {
        let mut by_id = HashMap::new();
        let mut by_label: HashMap<String, Vec<usize>> = HashMap::new();

        for (i, entry) in entries.iter().enumerate() {
            if let Some(previous) = by_id.insert(entry.asset_id, i) {
                return Err(toml::de::Error::custom(format!(
                    "duplicate asset_id {} at entries {previous} and {i}",
                    entry.asset_id
                )));
            }
            for label in &entry.labels {
                by_label.entry(label.clone()).or_default().push(i);
            }
        }

        let by_key = build_by_key(&entries, |key, previous, i| {
            toml::de::Error::custom(format!(
                "duplicate catalog key {key:?} at entries {previous} and {i}"
            ))
        })?;

        let mut by_group = HashMap::new();
        for (i, group) in groups.iter().enumerate() {
            if let Some(previous) = by_group.insert(group.id, i) {
                return Err(toml::de::Error::custom(format!(
                    "duplicate group id {:?} at groups {previous} and {i}",
                    group.id
                )));
            }
        }

        Ok(TomlCatalog {
            entries,
            groups,
            by_id,
            by_key,
            by_label,
            by_group,
        })
    }
}

impl Catalog for TomlCatalog {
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
// ComposableCatalog
// ---------------------------------------------------------------------------

/// Layers multiple catalogs, with later catalogs overriding earlier ones
/// for the same `AssetId`.
pub struct ComposableCatalog {
    catalogs: Vec<Box<dyn Catalog>>,
}

impl ComposableCatalog {
    pub fn new() -> ComposableCatalog {
        ComposableCatalog {
            catalogs: Vec::new(),
        }
    }

    pub fn add(&mut self, catalog: Box<dyn Catalog>) {
        self.catalogs.push(catalog);
    }
}

impl Default for ComposableCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl ComposableCatalog {
    fn total_entry_count(&self) -> usize {
        self.catalogs
            .iter()
            .map(|catalog| catalog.all_entries().len())
            .sum()
    }

    /// Resolve by ID, last-added wins.
    pub fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        for catalog in self.catalogs.iter().rev() {
            if let Some(entry) = catalog.resolve_id(id) {
                return Some(entry);
            }
        }
        None
    }

    pub fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        for catalog in self.catalogs.iter().rev() {
            if let Some(entry) = catalog.resolve_key(key) {
                return Some(entry);
            }
        }
        None
    }

    pub fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry> {
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::new();
        for catalog in self.catalogs.iter().rev() {
            for entry in catalog.resolve_label(label) {
                if seen.insert(entry.asset_id) {
                    result.push(entry);
                }
            }
        }
        result
    }

    pub fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        for catalog in self.catalogs.iter().rev() {
            if let Some(desc) = catalog.group_descriptor(id) {
                return Some(desc);
            }
        }
        None
    }

    /// Return all entries across all catalogs, with later catalogs
    /// overriding earlier ones for the same `AssetId`.
    pub fn all_entries(&self) -> Vec<&CatalogEntry> {
        let mut result = Vec::new();
        let mut seen = std::collections::HashSet::with_capacity(self.total_entry_count());
        for catalog in self.catalogs.iter().rev() {
            for entry in catalog.all_entries() {
                if seen.insert(entry.asset_id) {
                    result.push(entry);
                }
            }
        }
        result
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_toml() -> String {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        format!(
            r#"
[[groups]]
id = 1
file = "group_0.bin"
compression = "lz4"

[[entries]]
asset_id = "{id1}"
type_name = "Mesh"
content_group = 1
offset = 0
compressed_size = 1024
uncompressed_size = 2048
dependencies = ["{id2}"]
keys = ["meshes/hero.mesh"]
labels = ["level_1"]

[[entries]]
asset_id = "{id2}"
type_name = "Texture"
content_group = 1
offset = 1024
compressed_size = 512
uncompressed_size = 512
keys = ["textures/hero.png"]
labels = ["level_1", "level_2"]
"#,
        )
    }

    #[test]
    fn toml_catalog_parse() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        assert_eq!(catalog.entries.len(), 2);
        assert_eq!(catalog.groups.len(), 1);
    }

    #[test]
    fn toml_catalog_resolve_id() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let first_id = catalog.entries[0].asset_id;
        let entry = catalog.resolve_id(first_id).expect("should resolve");
        assert_eq!(entry.type_name, "Mesh");
    }

    #[test]
    fn toml_catalog_resolve_key() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let entry = catalog
            .resolve_key("meshes/hero.mesh")
            .expect("should resolve");
        assert_eq!(entry.type_name, "Mesh");
    }

    #[test]
    fn toml_catalog_resolve_label() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let entries = catalog.resolve_label("level_1");
        assert_eq!(entries.len(), 2);
        let entries = catalog.resolve_label("level_2");
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].type_name, "Texture");
    }

    #[test]
    fn toml_catalog_group_descriptor() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        let desc = catalog
            .group_descriptor(GroupId(1))
            .expect("should resolve");
        assert_eq!(desc.file, "group_0.bin");
        assert_eq!(desc.compression, Compression::Lz4);
    }

    #[test]
    fn toml_catalog_missing_returns_none() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        assert!(catalog.resolve_id(AssetId::NIL).is_none());
        assert!(catalog.resolve_key("nonexistent").is_none());
        assert!(catalog.resolve_label("nonexistent").is_empty());
        assert!(catalog.group_descriptor(GroupId(999)).is_none());
    }

    #[test]
    fn catalog_entry_serde_round_trip() {
        let entry = CatalogEntry {
            asset_id: AssetId::new(),
            type_name: "Mesh".to_string(),
            content_group: GroupId(1),
            offset: 0,
            compressed_size: 100,
            uncompressed_size: 200,
            dependencies: vec![AssetId::new()],
            keys: vec!["key".to_string()],
            labels: vec!["label".to_string()],
        };
        let s = toml::to_string(&entry).expect("serialize failed");
        let back: CatalogEntry = toml::from_str(&s).expect("deserialize failed");
        assert_eq!(entry, back);
    }

    #[test]
    fn group_descriptor_serde_round_trip() {
        let desc = GroupDescriptor {
            id: GroupId(5),
            file: "data.bin".to_string(),
            compression: Compression::Zstd,
            always_loaded: false,
        };
        let s = toml::to_string(&desc).expect("serialize failed");
        let back: GroupDescriptor = toml::from_str(&s).expect("deserialize failed");
        assert_eq!(desc, back);
    }

    #[test]
    fn composable_catalog_override() {
        let id = AssetId::new();
        let toml1 = format!(
            r#"
[[entries]]
asset_id = "{id}"
type_name = "MeshV1"
content_group = 1
offset = 0
compressed_size = 100
uncompressed_size = 200
keys = ["hero"]
"#,
        );
        let toml2 = format!(
            r#"
[[entries]]
asset_id = "{id}"
type_name = "MeshV2"
content_group = 2
offset = 0
compressed_size = 150
uncompressed_size = 300
keys = ["hero"]
"#,
        );

        let c1 = TomlCatalog::from_toml(&toml1).unwrap();
        let c2 = TomlCatalog::from_toml(&toml2).unwrap();

        let mut composable = ComposableCatalog::new();
        composable.add(Box::new(c1));
        composable.add(Box::new(c2));

        let entry = composable.resolve_id(id).expect("should resolve");
        assert_eq!(entry.type_name, "MeshV2", "later catalog should override");

        let entry = composable.resolve_key("hero").expect("should resolve");
        assert_eq!(entry.type_name, "MeshV2");
    }

    #[test]
    fn composable_catalog_empty() {
        let composable = ComposableCatalog::new();
        assert!(composable.resolve_id(AssetId::new()).is_none());
    }

    #[test]
    fn compression_serde_round_trip() {
        for c in [Compression::None, Compression::Lz4, Compression::Zstd] {
            #[derive(Serialize, Deserialize, PartialEq, Debug)]
            struct Wrapper {
                c: Compression,
            }
            let w = Wrapper { c };
            let s = toml::to_string(&w).unwrap();
            let back: Wrapper = toml::from_str(&s).unwrap();
            assert_eq!(w, back);
        }
    }

    #[test]
    fn toml_catalog_all_entries() {
        let toml_str = sample_toml();
        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        assert_eq!(catalog.all_entries().len(), 2);
    }

    #[test]
    fn toml_catalog_rejects_duplicate_asset_ids() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{id}"
type_name = "Mesh"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1

[[entries]]
asset_id = "{id}"
type_name = "Texture"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
"#,
        );

        let err = match TomlCatalog::from_toml(&toml_str) {
            Ok(_) => panic!("duplicate asset_id should be rejected"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("duplicate asset_id"));
    }

    #[test]
    fn toml_catalog_rejects_duplicate_keys() {
        let id1 = AssetId::new();
        let id2 = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{id1}"
type_name = "Mesh"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["shared"]

[[entries]]
asset_id = "{id2}"
type_name = "Texture"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["shared"]
"#,
        );

        let err = match TomlCatalog::from_toml(&toml_str) {
            Ok(_) => panic!("duplicate catalog key should be rejected"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("duplicate catalog key"));
    }

    #[test]
    fn toml_catalog_resolve_key_prefix_insensitive() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{id}"
type_name = "Texture"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["assets/ui/crosshair.png"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");

        // Verbatim stored key still resolves.
        assert_eq!(
            catalog
                .resolve_key("assets/ui/crosshair.png")
                .expect("verbatim should resolve")
                .asset_id,
            id
        );
        // Project-relative normalized alias resolves.
        assert_eq!(
            catalog
                .resolve_key("ui/crosshair.png")
                .expect("relative alias should resolve")
                .asset_id,
            id
        );
    }

    #[test]
    fn toml_catalog_alias_does_not_shadow_primary_key() {
        // Entry A's verbatim key normalizes to "ui/crosshair.png"; entry B has
        // that exact string as its PRIMARY key. The primary key must win over
        // A's alias, and the alias collision must not error.
        let id_a = AssetId::new();
        let id_b = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{id_a}"
type_name = "Texture"
content_group = 1
offset = 0
compressed_size = 1
uncompressed_size = 1
keys = ["assets/ui/crosshair.png"]

[[entries]]
asset_id = "{id_b}"
type_name = "Texture"
content_group = 1
offset = 1
compressed_size = 1
uncompressed_size = 1
keys = ["ui/crosshair.png"]
"#,
        );

        let catalog = TomlCatalog::from_toml(&toml_str).expect("parse failed");
        // Primary key wins over the alias.
        assert_eq!(
            catalog.resolve_key("ui/crosshair.png").unwrap().asset_id,
            id_b
        );
        // Entry A still resolvable by its verbatim key.
        assert_eq!(
            catalog
                .resolve_key("assets/ui/crosshair.png")
                .unwrap()
                .asset_id,
            id_a
        );
    }

    #[test]
    fn toml_catalog_rejects_duplicate_group_ids() {
        let toml_str = r#"
[[groups]]
id = 1
file = "a.bin"
compression = "none"

[[groups]]
id = 1
file = "b.bin"
compression = "none"
"#;

        let err = match TomlCatalog::from_toml(toml_str) {
            Ok(_) => panic!("duplicate group id should be rejected"),
            Err(err) => err,
        };
        assert!(err.to_string().contains("duplicate group id"));
    }
}
