use std::collections::HashMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;
use crate::uri::{AssetKey, AssetUriError};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct RegistryEntry {
    pub id: AssetId,
    pub path: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub key: Option<AssetKey>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub type_name: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub labels: Vec<String>,
    #[serde(skip)]
    pub file_id: Option<u64>,
}

#[derive(Debug, Serialize, Deserialize)]
struct RegistryFile {
    assets: Vec<RegistryEntry>,
}

#[derive(Clone)]
pub struct AssetRegistry {
    entries: Vec<RegistryEntry>,
    by_id: HashMap<AssetId, usize>,
    by_path: HashMap<String, usize>,
    by_key: HashMap<AssetKey, usize>,
}

impl AssetRegistry {
    pub fn new() -> Self {
        AssetRegistry {
            entries: Vec::new(),
            by_id: HashMap::new(),
            by_path: HashMap::new(),
            by_key: HashMap::new(),
        }
    }

    pub fn from_toml(s: &str) -> Result<Self, AssetRegistryError> {
        let file: RegistryFile = toml::from_str(s)?;
        let mut registry = AssetRegistry::new();
        for mut entry in file.assets {
            entry.key = Some(match entry.key {
                Some(key) => AssetKey::parse(key.as_str()).map_err(asset_key_err)?,
                None => project_key_for_path(&entry.path)?,
            });
            entry.file_id = None;
            let idx = registry.entries.len();
            if registry.by_id.insert(entry.id, idx).is_some() {
                return Err(AssetRegistryError::Duplicate(entry.id.to_string()));
            }
            if registry.by_path.insert(entry.path.clone(), idx).is_some() {
                return Err(AssetRegistryError::Duplicate(entry.path.clone()));
            }
            if let Some(key) = &entry.key {
                if registry.by_key.insert(key.clone(), idx).is_some() {
                    return Err(AssetRegistryError::Duplicate(key.to_string()));
                }
            }
            registry.entries.push(entry);
        }
        Ok(registry)
    }

    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        let file = RegistryFile {
            assets: self.entries.clone(),
        };
        Ok(toml::to_string(&file)?)
    }

    pub fn register(&mut self, path: &str) -> AssetId {
        let key = project_key_for_path(path).ok();
        match self.register_entry(path, key.clone(), None, None) {
            Ok(id) => id,
            Err(_) => self
                .lookup_by_path(path)
                .or_else(|| key.as_ref().and_then(|key| self.lookup_by_key(key)))
                .map(|entry| entry.id)
                .unwrap_or_else(|| {
                    self.register_entry(path, None, None, None)
                        .expect("unkeyed asset registration should not conflict")
                }),
        }
    }

    pub fn register_with_key(
        &mut self,
        path: &str,
        key: AssetKey,
    ) -> Result<AssetId, AssetRegistryError> {
        self.register_entry(path, Some(key), None, None)
    }

    pub fn register_with_type(&mut self, path: &str, type_name: impl Into<String>) -> AssetId {
        let key = project_key_for_path(path).ok();
        let type_name = Some(type_name.into());
        match self.register_entry(path, key.clone(), None, type_name.clone()) {
            Ok(id) => id,
            Err(_) => {
                if let Some(entry) = self
                    .lookup_by_path(path)
                    .or_else(|| key.as_ref().and_then(|key| self.lookup_by_key(key)))
                {
                    entry.id
                } else {
                    self.register_entry(path, None, None, type_name)
                        .expect("unkeyed typed asset registration should not conflict")
                }
            }
        }
    }

    pub fn register_with_id_and_key(
        &mut self,
        id: AssetId,
        path: &str,
        key: AssetKey,
    ) -> Result<AssetId, AssetRegistryError> {
        self.register_entry(path, Some(key), Some(id), None)
    }

    pub fn register_with_id_key_and_type(
        &mut self,
        id: AssetId,
        path: &str,
        key: AssetKey,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        self.register_entry(path, Some(key), Some(id), Some(type_name.into()))
    }

    fn register_entry(
        &mut self,
        path: &str,
        key: Option<AssetKey>,
        explicit_id: Option<AssetId>,
        type_name: Option<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        if let Some(&idx) = self.by_path.get(path) {
            let existing = &self.entries[idx];
            let existing_id = existing.id;
            if explicit_id.is_some_and(|id| id != existing.id)
                || key
                    .as_ref()
                    .is_some_and(|key| existing.key.as_ref() != Some(key))
            {
                return Err(AssetRegistryError::Duplicate(path.to_string()));
            }
            if let Some(type_name) = type_name {
                self.entries[idx].type_name = Some(type_name);
            }
            return Ok(existing_id);
        }
        if let Some(key) = &key {
            if let Some(&idx) = self.by_key.get(key) {
                let existing = &self.entries[idx];
                let existing_id = existing.id;
                if explicit_id.is_some_and(|id| id != existing.id) || existing.path != path {
                    return Err(AssetRegistryError::Duplicate(key.to_string()));
                }
                if let Some(type_name) = type_name {
                    self.entries[idx].type_name = Some(type_name);
                }
                return Ok(existing_id);
            }
        }
        if let Some(id) = explicit_id {
            if self.by_id.contains_key(&id) {
                return Err(AssetRegistryError::Duplicate(id.to_string()));
            }
        }

        let id = explicit_id.unwrap_or_default();
        let idx = self.entries.len();
        #[cfg(unix)]
        let file_id = {
            use std::os::unix::fs::MetadataExt;
            std::fs::metadata(path).ok().map(|m| m.ino())
        };
        #[cfg(not(unix))]
        let file_id: Option<u64> = None;
        let entry = RegistryEntry {
            id,
            path: path.to_string(),
            key: key.clone(),
            type_name,
            labels: Vec::new(),
            file_id,
        };
        self.by_id.insert(id, idx);
        self.by_path.insert(path.to_string(), idx);
        if let Some(key) = key {
            self.by_key.insert(key, idx);
        }
        self.entries.push(entry);
        Ok(id)
    }

    pub fn lookup(&self, id: AssetId) -> Option<&RegistryEntry> {
        self.by_id.get(&id).map(|&idx| &self.entries[idx])
    }

    pub fn lookup_by_path(&self, path: &str) -> Option<&RegistryEntry> {
        self.by_path.get(path).map(|&idx| &self.entries[idx])
    }

    pub fn lookup_by_key(&self, key: &AssetKey) -> Option<&RegistryEntry> {
        self.by_key.get(key).map(|&idx| &self.entries[idx])
    }

    pub fn lookup_by_file_id(&self, file_id: u64) -> Option<AssetId> {
        self.entries
            .iter()
            .find(|e| e.file_id == Some(file_id))
            .map(|e| e.id)
    }

    pub fn all_entries(&self) -> &[RegistryEntry] {
        &self.entries
    }

    pub fn remove(&mut self, id: AssetId) -> Option<RegistryEntry> {
        let index = self.by_id.get(&id).copied()?;
        let removed = self.entries.remove(index);
        self.rebuild_indexes();
        Some(removed)
    }

    fn rebuild_indexes(&mut self) {
        self.by_id.clear();
        self.by_path.clear();
        self.by_key.clear();
        for (index, entry) in self.entries.iter().enumerate() {
            self.by_id.insert(entry.id, index);
            self.by_path.insert(entry.path.clone(), index);
            if let Some(key) = &entry.key {
                self.by_key.insert(key.clone(), index);
            }
        }
    }
}

fn project_key_for_path(path: &str) -> Result<AssetKey, AssetRegistryError> {
    let normalized = path.replace('\\', "/").trim_start_matches('/').to_string();
    let key_path = if normalized == "assets" || normalized.starts_with("assets/") {
        normalized
    } else {
        format!("assets/{normalized}")
    };
    AssetKey::project(key_path).map_err(asset_key_err)
}

fn asset_key_err(err: AssetUriError) -> AssetRegistryError {
    AssetRegistryError::InvalidAssetKey(err.to_string())
}

impl Default for AssetRegistry {
    fn default() -> Self {
        AssetRegistry::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_toml_to_toml_round_trip() {
        let toml_str = r#"
[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "meshes/hero.glb"
"#;
        let registry = AssetRegistry::from_toml(toml_str).expect("parse");
        let serialized = registry.to_toml().expect("serialize");
        let registry2 = AssetRegistry::from_toml(&serialized).expect("re-parse");
        assert_eq!(registry.all_entries(), registry2.all_entries());
    }

    #[test]
    fn register_new_asset_creates_entry_with_unique_id() {
        let mut registry = AssetRegistry::new();
        let id1 = registry.register("textures/a.png");
        let id2 = registry.register("textures/b.png");
        assert_ne!(id1, id2);
        assert_eq!(registry.all_entries().len(), 2);
    }

    #[test]
    fn lookup_by_id() {
        let mut registry = AssetRegistry::new();
        let id = registry.register("meshes/cube.glb");
        let entry = registry.lookup(id).expect("entry missing");
        assert_eq!(entry.id, id);
        assert_eq!(entry.path, "meshes/cube.glb");
    }

    #[test]
    fn lookup_by_path() {
        let mut registry = AssetRegistry::new();
        let id = registry.register("shaders/pbr.wgsl");
        let entry = registry
            .lookup_by_path("shaders/pbr.wgsl")
            .expect("entry missing");
        assert_eq!(entry.id, id);
    }

    #[test]
    fn register_and_lookup_round_trip() {
        let mut registry = AssetRegistry::new();
        let id = registry.register("audio/ambient.ogg");
        let by_id = registry.lookup(id).expect("by id");
        let by_path = registry
            .lookup_by_path("audio/ambient.ogg")
            .expect("by path");
        assert_eq!(by_id.id, by_path.id);
        assert_eq!(by_id.path, by_path.path);
    }

    #[test]
    fn remove_reindexes_remaining_id_path_and_key_lookups() {
        let mut registry = AssetRegistry::new();
        let first_id = registry.register("textures/first.png");
        let removed_id = registry.register("textures/removed.png");
        let last_id = registry.register("textures/last.png");

        let removed = registry.remove(removed_id).expect("removed entry");

        assert_eq!(removed.id, removed_id);
        assert_eq!(removed.path, "textures/removed.png");
        assert!(registry.lookup(removed_id).is_none());
        assert!(registry.lookup_by_path("textures/removed.png").is_none());
        assert!(registry
            .lookup_by_key(&AssetKey::project("assets/textures/removed.png").unwrap())
            .is_none());

        for (id, path) in [
            (first_id, "textures/first.png"),
            (last_id, "textures/last.png"),
        ] {
            assert_eq!(
                registry.lookup(id).map(|entry| entry.path.as_str()),
                Some(path)
            );
            assert_eq!(
                registry.lookup_by_path(path).map(|entry| entry.id),
                Some(id)
            );
            assert_eq!(
                registry
                    .lookup_by_key(&AssetKey::project(format!("assets/{path}")).unwrap())
                    .map(|entry| entry.id),
                Some(id)
            );
        }

        assert_eq!(
            registry
                .all_entries()
                .iter()
                .map(|entry| entry.id)
                .collect::<Vec<_>>(),
            vec![first_id, last_id]
        );
    }

    #[test]
    fn duplicate_path_register_returns_same_id() {
        let mut registry = AssetRegistry::new();
        let id1 = registry.register("textures/rock.png");
        let id2 = registry.register("textures/rock.png");
        assert_eq!(id1, id2);
        assert_eq!(registry.all_entries().len(), 1);
    }

    #[test]
    fn empty_registry_round_trip() {
        let registry = AssetRegistry::new();
        let toml_str = registry.to_toml().expect("serialize");
        let registry2 = AssetRegistry::from_toml(&toml_str).expect("parse");
        assert_eq!(registry2.all_entries().len(), 0);
    }

    #[test]
    fn lookup_missing_returns_none() {
        let registry = AssetRegistry::new();
        let missing_id = AssetId::new();
        assert!(registry.lookup(missing_id).is_none());
        assert!(registry.lookup_by_path("nonexistent/path").is_none());
    }

    #[test]
    fn all_entries_returns_correct_count() {
        let mut registry = AssetRegistry::new();
        registry.register("a.png");
        registry.register("b.png");
        registry.register("c.png");
        assert_eq!(registry.all_entries().len(), 3);
    }

    #[test]
    fn catalog_entry_metadata_snapshot() {
        use acacia_core::AssetId;
        use uuid::Uuid;

        let fixed_uuid =
            Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").expect("parse fixed uuid");
        let id = AssetId::from_uuid(fixed_uuid);

        let entry = RegistryEntry {
            id,
            path: "textures/hero_diffuse.png".to_string(),
            key: Some(AssetKey::project("assets/textures/hero_diffuse.png").unwrap()),
            type_name: Some("Texture".to_string()),
            labels: Vec::new(),
            file_id: None,
        };

        insta::assert_json_snapshot!("registry_entry_metadata", entry);
    }

    #[test]
    fn register_assigns_project_key() {
        let mut registry = AssetRegistry::new();
        let id = registry.register("textures/rock.png");
        let entry = registry.lookup(id).unwrap();
        assert_eq!(
            entry.key.as_ref().map(AssetKey::as_str),
            Some("project://assets/textures/rock.png")
        );
    }

    #[test]
    fn lookup_by_asset_key() {
        let mut registry = AssetRegistry::new();
        let key = AssetKey::project("textures/rock.png").unwrap();
        let id = registry
            .register_with_key("textures/rock.png", key.clone())
            .unwrap();
        assert_eq!(registry.lookup_by_key(&key).unwrap().id, id);
    }

    #[test]
    fn explicit_id_registration_preserves_package_identity() {
        let mut registry = AssetRegistry::new();
        let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
        let id = key.deterministic_id();
        let registered = registry
            .register_with_id_and_key(id, "pixel-fx::effects/bloom.wgsl", key.clone())
            .unwrap();
        assert_eq!(registered, id);
        assert_eq!(registry.lookup_by_key(&key).unwrap().id, id);
    }

    #[test]
    fn keyed_registration_rejects_path_key_alias() {
        let mut registry = AssetRegistry::new();
        let first_key = AssetKey::project("textures/rock.png").unwrap();
        let second_key = AssetKey::project("textures/other.png").unwrap();
        registry
            .register_with_key("textures/rock.png", first_key)
            .unwrap();

        let result = registry.register_with_key("textures/rock.png", second_key);
        assert!(matches!(result, Err(AssetRegistryError::Duplicate(_))));
    }

    #[test]
    fn registry_toml_keys_are_canonicalized() {
        let toml_str = r#"
[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "textures/rock.png"
key = "project://assets/./textures//rock.png"
"#;
        let registry = AssetRegistry::from_toml(toml_str).expect("parse");
        let entry = registry
            .lookup_by_path("textures/rock.png")
            .expect("entry missing");
        assert_eq!(
            entry.key.as_ref().map(AssetKey::as_str),
            Some("project://assets/textures/rock.png")
        );
    }
}
