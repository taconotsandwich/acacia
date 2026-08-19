use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};

use acacia_core::AssetId;

use crate::catalog::{CatalogEntry, Compression, GroupDescriptor, GroupId};
use crate::error::AssetError;
use crate::provider::AssetProvider;

// ---------------------------------------------------------------------------
// DevelopmentCatalog
// ---------------------------------------------------------------------------

/// A catalog for development use. Resolves assets from an
/// `AssetRegistry` and `ImportManifest` rather than packed content groups.
/// Each asset maps to a file in the `.acacia-cache/` directory.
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
            compression: Compression::None,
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

    fn resolve_label(&self, _label: &str) -> Vec<&CatalogEntry> {
        Vec::new()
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

/// Provider that reads assets from the `.acacia-cache/` directory.
/// Each asset's group descriptor file field contains the cache file path.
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
    fn can_serve(&self, _group: &GroupDescriptor) -> bool {
        true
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
mod tests {
    use super::*;
    use crate::catalog::Catalog;

    #[test]
    fn development_catalog_register_and_resolve_id() {
        let mut catalog = DevelopmentCatalog::new();
        let id = AssetId::new();
        catalog.register(id, "acacia.mesh.mesh", "mesh_cache.bin", None);

        let entry = catalog.resolve_id(id).expect("should resolve");
        assert_eq!(entry.type_name, "acacia.mesh.mesh");
    }

    #[test]
    fn development_catalog_resolve_key() {
        let mut catalog = DevelopmentCatalog::new();
        let id = AssetId::new();
        catalog.register(
            id,
            "acacia.image.texture",
            "tex.bin",
            Some("textures/hero.png"),
        );

        let entry = catalog
            .resolve_key("textures/hero.png")
            .expect("should resolve");
        assert_eq!(entry.asset_id, id);
    }

    #[test]
    fn development_catalog_missing_returns_none() {
        let catalog = DevelopmentCatalog::new();
        assert!(catalog.resolve_id(AssetId::new()).is_none());
        assert!(catalog.resolve_key("nope").is_none());
    }

    #[test]
    fn development_catalog_group_descriptor() {
        let mut catalog = DevelopmentCatalog::new();
        let id = AssetId::new();
        catalog.register(id, "acacia.mesh.mesh", "mesh.bin", None);

        let entry = catalog.resolve_id(id).unwrap();
        let group = catalog
            .group_descriptor(entry.content_group)
            .expect("should resolve");
        assert_eq!(group.file, "mesh.bin");
    }

    #[test]
    fn development_provider_reads_cache_file() {
        let cache_dir =
            std::env::temp_dir().join(format!("acacia-development-test-{}", std::process::id()));
        std::fs::create_dir_all(&cache_dir).unwrap();

        let test_file = cache_dir.join("test_asset.bin");
        std::fs::write(&test_file, b"test data").unwrap();

        let provider = DevelopmentProvider::new(&cache_dir);
        let group = GroupDescriptor {
            id: GroupId(0),
            file: "test_asset.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        };
        let entry = CatalogEntry {
            asset_id: AssetId::new(),
            type_name: "Test".to_string(),
            content_group: GroupId(0),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![],
            keys: vec![],
            labels: vec![],
        };

        let data = provider.fetch(&group, &entry).expect("should read");
        assert_eq!(data, b"test data");

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn development_provider_missing_file_returns_error() {
        let provider = DevelopmentProvider::new("/nonexistent/path");
        let group = GroupDescriptor {
            id: GroupId(0),
            file: "missing.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        };
        let entry = CatalogEntry {
            asset_id: AssetId::new(),
            type_name: "Test".to_string(),
            content_group: GroupId(0),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![],
            keys: vec![],
            labels: vec![],
        };

        let result = provider.fetch(&group, &entry);
        assert!(result.is_err());
    }

    #[test]
    fn development_provider_rejects_parent_cache_path() {
        let cache_dir =
            std::env::temp_dir().join(format!("acacia-development-path-{}", std::process::id()));
        std::fs::create_dir_all(&cache_dir).unwrap();

        let provider = DevelopmentProvider::new(&cache_dir);
        let group = GroupDescriptor {
            id: GroupId(0),
            file: "../outside.bin".to_string(),
            compression: Compression::None,
            always_loaded: false,
        };
        let entry = CatalogEntry {
            asset_id: AssetId::new(),
            type_name: "Test".to_string(),
            content_group: GroupId(0),
            offset: 0,
            compressed_size: 0,
            uncompressed_size: 0,
            dependencies: vec![],
            keys: vec![],
            labels: vec![],
        };

        let result = provider.fetch(&group, &entry);
        assert!(matches!(result, Err(AssetError::Provider(_))));

        let _ = std::fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn development_provider_rejects_symlink_escape() {
        #[cfg(unix)]
        {
            let base = std::env::temp_dir().join(format!(
                "acacia-development-symlink-{}-{}",
                std::process::id(),
                std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let cache_dir = base.join("cache");
            let outside = base.join("outside");
            std::fs::create_dir_all(&cache_dir).unwrap();
            std::fs::create_dir_all(&outside).unwrap();
            std::fs::write(outside.join("asset.bin"), b"data").unwrap();
            std::os::unix::fs::symlink(&outside, cache_dir.join("link")).unwrap();

            let provider = DevelopmentProvider::new(&cache_dir);
            let group = GroupDescriptor {
                id: GroupId(0),
                file: "link/asset.bin".to_string(),
                compression: Compression::None,
                always_loaded: false,
            };
            let entry = CatalogEntry {
                asset_id: AssetId::new(),
                type_name: "Test".to_string(),
                content_group: GroupId(0),
                offset: 0,
                compressed_size: 0,
                uncompressed_size: 0,
                dependencies: vec![],
                keys: vec![],
                labels: vec![],
            };

            let result = provider.fetch(&group, &entry);
            assert!(matches!(result, Err(AssetError::Provider(_))));

            let _ = std::fs::remove_dir_all(&base);
        }
    }
}
