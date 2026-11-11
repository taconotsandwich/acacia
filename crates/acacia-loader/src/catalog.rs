use std::collections::HashMap;

#[cfg(any(feature = "authoring", test))]
use acacia_asset::AssetKey;
use acacia_core::AssetId;
#[cfg(any(feature = "authoring", test))]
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
#[serde(deny_unknown_fields)]
pub struct GroupDescriptor {
    pub id: GroupId,
    pub file: String,
    pub compression: Compression,
    #[serde(default)]
    pub always_loaded: bool,
}

/// Build the `by_key` lookup map for a slice of entries.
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
    Ok(by_key)
}

// ---------------------------------------------------------------------------
// CatalogEntry
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CatalogEntry {
    pub asset_id: AssetId,
    pub type_name: String,
    pub content_group: GroupId,
    pub offset: u64,
    pub compressed_size: u32,
    pub uncompressed_size: u32,
    #[serde(default)]
    pub dependencies: Vec<AssetId>,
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

#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct TomlCatalogFile {
    schema: u32,
    #[serde(default)]
    groups: Vec<GroupDescriptor>,
    #[serde(default)]
    entries: Vec<CatalogEntry>,
}

#[cfg(any(feature = "authoring", test))]
const TOML_CATALOG_SCHEMA_V1: u32 = 1;

/// A debug-format catalog backed by TOML. Suitable for development builds.
#[cfg(any(feature = "authoring", test))]
pub struct TomlCatalog {
    entries: Vec<CatalogEntry>,
    groups: Vec<GroupDescriptor>,
    by_id: HashMap<AssetId, usize>,
    by_key: HashMap<String, usize>,
    by_label: HashMap<String, Vec<usize>>,
    by_group: HashMap<GroupId, usize>,
}

#[cfg(any(feature = "authoring", test))]
impl TomlCatalog {
    /// Parse a `TomlCatalog` from a TOML string.
    pub fn from_toml(s: &str) -> Result<TomlCatalog, toml::de::Error> {
        let file: TomlCatalogFile = toml::from_str(s)?;
        if file.schema != TOML_CATALOG_SCHEMA_V1 {
            return Err(toml::de::Error::custom(format!(
                "catalog: unsupported version {}; expected {TOML_CATALOG_SCHEMA_V1}",
                file.schema
            )));
        }
        Self::from_parts(file.entries, file.groups)
    }

    fn from_parts(
        entries: Vec<CatalogEntry>,
        groups: Vec<GroupDescriptor>,
    ) -> Result<TomlCatalog, toml::de::Error> {
        let mut by_id = HashMap::new();
        let mut by_label: HashMap<String, Vec<usize>> = HashMap::new();

        for (i, entry) in entries.iter().enumerate() {
            if entry.type_name.trim().is_empty() {
                return Err(toml::de::Error::custom(format!(
                    "catalog entry {i} has an empty type_name"
                )));
            }
            if entry.keys.is_empty() {
                return Err(toml::de::Error::custom(format!(
                    "catalog entry {i} has no canonical asset key"
                )));
            }
            for key in &entry.keys {
                AssetKey::parse(key).map_err(|error| {
                    toml::de::Error::custom(format!(
                        "catalog entry {i} has invalid asset key {key:?}: {error}"
                    ))
                })?;
            }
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

#[cfg(any(feature = "authoring", test))]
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

    pub fn add(&mut self, catalog: Box<dyn Catalog>) -> usize {
        let index = self.catalogs.len();
        self.catalogs.push(catalog);
        index
    }

    #[cfg(feature = "authoring")]
    pub(crate) fn replace(&mut self, index: usize, catalog: Box<dyn Catalog>) {
        self.catalogs[index] = catalog;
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
#[path = "tests/catalog/mod.rs"]
mod tests;
