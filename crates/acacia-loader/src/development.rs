use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use acacia_core::{AssetId, PackCompression};

use crate::catalog::{CatalogEntry, GroupDescriptor, GroupId};
use crate::error::AssetError;
use crate::provider::AssetProvider;

#[cfg(feature = "authoring")]
mod project_import;
#[cfg(feature = "authoring")]
pub use project_import::{decode_failures, mount_project_imports};

// ---------------------------------------------------------------------------
// DevelopmentCatalog
// ---------------------------------------------------------------------------

/// A catalog for development use. Resolves assets from an
/// `AssetRegistry` and `ImportManifest` rather than packed content groups.
/// Each asset maps to a file below the directory its provider is rooted at.
pub struct DevelopmentCatalog {
    entries: Vec<CatalogEntry>,
    by_id: HashMap<AssetId, usize>,
    by_key: HashMap<String, usize>,
    groups: Vec<GroupDescriptor>,
    by_group: HashMap<GroupId, usize>,
}

impl DevelopmentCatalog {
    /// Build a development catalog from a set of assets.
    /// Each asset gets its own virtual "group" pointing to its cache file.
    pub fn new() -> DevelopmentCatalog {
        DevelopmentCatalog {
            entries: Vec::new(),
            by_id: HashMap::new(),
            by_key: HashMap::new(),
            groups: Vec::new(),
            by_group: HashMap::new(),
        }
    }

    /// Register an asset with its cache file path and optional key.
    pub fn register(&mut self, id: AssetId, type_name: &str, cache_file: &str, key: Option<&str>) {
        let group_id = GroupId(self.groups.len() as u32);

        let group = GroupDescriptor {
            id: group_id,
            file: cache_file.to_string(),
            compression: PackCompression::None,
            always_loaded: false,
        };
        let gi = self.groups.len();
        self.groups.push(group);
        self.by_group.insert(group_id, gi);

        let mut keys = Vec::new();
        if let Some(k) = key {
            keys.push(k.to_string());
        }

        let idx = self.entries.len();
        self.by_id.insert(id, idx);
        for k in &keys {
            self.by_key.insert(k.clone(), idx);
        }

        let entry = CatalogEntry {
            asset_id: id,
            type_name: type_name.to_string(),
            content_group: group_id,
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![],
            keys,
            labels: vec![],
        };
        self.entries.push(entry);
    }
}

impl Default for DevelopmentCatalog {
    fn default() -> Self {
        Self::new()
    }
}

impl crate::catalog::Catalog for DevelopmentCatalog {
    fn resolve_id(&self, id: AssetId) -> Option<&CatalogEntry> {
        self.by_id.get(&id).map(|&i| &self.entries[i])
    }

    fn resolve_key(&self, key: &str) -> Option<&CatalogEntry> {
        self.by_key.get(key).map(|&i| &self.entries[i])
    }

    fn resolve_label(&self, label: &str) -> Vec<&CatalogEntry> {
        self.entries
            .iter()
            .filter(|entry| entry.labels.iter().any(|value| value == label))
            .collect()
    }

    fn group_descriptor(&self, id: GroupId) -> Option<&GroupDescriptor> {
        self.by_group.get(&id).map(|&i| &self.groups[i])
    }

    fn all_entries(&self) -> &[CatalogEntry] {
        &self.entries
    }
}

// ---------------------------------------------------------------------------
// DevelopmentProvider
// ---------------------------------------------------------------------------

/// Provider that reads assets from a directory it is rooted at -- the project
/// root, in the editor. Each asset's group descriptor file field contains the
/// path relative to it.
pub struct DevelopmentProvider {
    cache_dir: PathBuf,
}

impl DevelopmentProvider {
    pub fn new(cache_dir: impl Into<PathBuf>) -> DevelopmentProvider {
        DevelopmentProvider {
            cache_dir: cache_dir.into(),
        }
    }

    pub fn cache_dir(&self) -> &Path {
        &self.cache_dir
    }

    fn cache_path(&self, group: &GroupDescriptor) -> Result<PathBuf, AssetError> {
        let group_file = Path::new(&group.file);
        if group_file.is_absolute()
            || group_file.components().any(|component| {
                matches!(
                    component,
                    Component::ParentDir | Component::RootDir | Component::Prefix(_)
                )
            })
        {
            return Err(AssetError::Provider(format!(
                "development cache path {} escapes cache root {}",
                group.file,
                self.cache_dir.display()
            )));
        }

        let root = std::fs::canonicalize(&self.cache_dir)?;
        let path = std::fs::canonicalize(root.join(group_file))?;
        if !path.starts_with(&root) {
            return Err(AssetError::Provider(format!(
                "development cache path {} escapes cache root {}",
                group.file,
                root.display()
            )));
        }
        Ok(path)
    }
}

impl AssetProvider for DevelopmentProvider {
    /// A cached group file holds what the catalog places in it.
    fn can_serve(&self, group: &GroupDescriptor, _entry: &CatalogEntry) -> bool {
        self.cache_path(group).is_ok()
    }

    fn fetch(&self, group: &GroupDescriptor, _entry: &CatalogEntry) -> Result<Vec<u8>, AssetError> {
        let path = self.cache_path(group)?;
        std::fs::read(&path).map_err(AssetError::from)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/development/mod.rs"]
mod tests;
