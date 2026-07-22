use std::collections::HashMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;
use crate::uri::{AssetKey, AssetUriError};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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

#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct RegistryFile {
    schema: u32,
    assets: Vec<RegistryEntry>,
}

pub const REGISTRY_SCHEMA_V1: u32 = 1;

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

    #[cfg(any(feature = "authoring", test))]
    pub fn from_toml(s: &str) -> Result<Self, AssetRegistryError> {
        let file: RegistryFile = toml::from_str(s)?;
        if file.schema != REGISTRY_SCHEMA_V1 {
            return Err(AssetRegistryError::UnsupportedSchema {
                kind: "asset registry",
                version: file.schema,
                expected: REGISTRY_SCHEMA_V1,
            });
        }
        let mut registry = AssetRegistry::new();
        for mut entry in file.assets {
            let key = entry.key.take().ok_or_else(|| {
                AssetRegistryError::InvalidAssetKey(format!(
                    "asset {} is missing its canonical key",
                    entry.id
                ))
            })?;
            entry.key = Some(AssetKey::parse(key.as_str()).map_err(asset_key_err)?);
            validate_type_name(&entry)?;
            validate_entry_path(&entry)?;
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

    #[cfg(any(feature = "authoring", test))]
    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        for entry in &self.entries {
            if entry.key.is_none() {
                return Err(AssetRegistryError::InvalidAssetKey(format!(
                    "asset {} is missing its canonical key",
                    entry.id
                )));
            }
            validate_type_name(entry)?;
            validate_entry_path(entry)?;
        }
        let file = RegistryFile {
            schema: REGISTRY_SCHEMA_V1,
            assets: self.entries.clone(),
        };
        Ok(toml::to_string(&file)?)
    }

    pub fn register_with_key_and_type(
        &mut self,
        path: &str,
        key: AssetKey,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        self.register_entry(
            path,
            key,
            None,
            validate_registration_type(type_name.into())?,
        )
    }

    pub fn register_with_type(
        &mut self,
        path: &str,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        let key = project_key_for_path(path)?;
        self.register_entry(
            path,
            key,
            None,
            validate_registration_type(type_name.into())?,
        )
    }

    pub fn register_with_id_key_and_type(
        &mut self,
        id: AssetId,
        path: &str,
        key: AssetKey,
        type_name: impl Into<String>,
    ) -> Result<AssetId, AssetRegistryError> {
        self.register_entry(
            path,
            key,
            Some(id),
            validate_registration_type(type_name.into())?,
        )
    }

    fn register_entry(
        &mut self,
        path: &str,
        key: AssetKey,
        explicit_id: Option<AssetId>,
        type_name: String,
    ) -> Result<AssetId, AssetRegistryError> {
        validate_path_for_key(path, &key)?;
        if let Some(&idx) = self.by_path.get(path) {
            let existing = &self.entries[idx];
            let existing_id = existing.id;
            if explicit_id.is_some_and(|id| id != existing.id)
                || existing.key.as_ref() != Some(&key)
            {
                return Err(AssetRegistryError::Duplicate(path.to_string()));
            }
            self.entries[idx].type_name = Some(type_name);
            return Ok(existing_id);
        }
        if let Some(&idx) = self.by_key.get(&key) {
            let existing = &self.entries[idx];
            let existing_id = existing.id;
            if explicit_id.is_some_and(|id| id != existing.id) || existing.path != path {
                return Err(AssetRegistryError::Duplicate(key.to_string()));
            }
            self.entries[idx].type_name = Some(type_name);
            return Ok(existing_id);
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
            key: Some(key.clone()),
            type_name: Some(type_name),
            labels: Vec::new(),
            file_id,
        };
        self.by_id.insert(id, idx);
        self.by_path.insert(path.to_string(), idx);
        self.by_key.insert(key, idx);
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
    let key = AssetKey::project(path).map_err(asset_key_err)?;
    validate_path_for_key(path, &key)?;
    Ok(key)
}

fn asset_key_err(err: AssetUriError) -> AssetRegistryError {
    AssetRegistryError::InvalidAssetKey(err.to_string())
}

fn validate_registration_type(type_name: String) -> Result<String, AssetRegistryError> {
    if type_name.is_empty() || type_name.trim() != type_name {
        return Err(AssetRegistryError::Import(
            "asset type identifier must be nonempty and canonical".to_string(),
        ));
    }
    Ok(type_name)
}

#[cfg(any(feature = "authoring", test))]
fn validate_type_name(entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
    let type_name = entry.type_name.as_deref().ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "asset {} is missing its canonical type identifier",
            entry.id
        ))
    })?;
    if type_name.is_empty() || type_name.trim() != type_name {
        return Err(AssetRegistryError::Import(format!(
            "asset {} has an invalid canonical type identifier",
            entry.id
        )));
    }
    Ok(())
}

fn canonical_path_for_key(key: &AssetKey) -> String {
    if key.scheme() == "project" {
        let mut path = key.path_without_scheme().to_string();
        if let Some(fragment) = key.fragment() {
            path.push('#');
            path.push_str(fragment);
        }
        path
    } else {
        key.to_string()
    }
}

fn validate_path_for_key(path: &str, key: &AssetKey) -> Result<(), AssetRegistryError> {
    let canonical = canonical_path_for_key(key);
    if path != canonical {
        return Err(AssetRegistryError::InvalidAssetKey(format!(
            "asset path '{path}' does not match canonical key path '{canonical}'"
        )));
    }
    Ok(())
}

#[cfg(any(feature = "authoring", test))]
fn validate_entry_path(entry: &RegistryEntry) -> Result<(), AssetRegistryError> {
    let key = entry.key.as_ref().ok_or_else(|| {
        AssetRegistryError::InvalidAssetKey(format!(
            "asset {} is missing its canonical key",
            entry.id
        ))
    })?;
    validate_path_for_key(&entry.path, key)
}

impl Default for AssetRegistry {
    fn default() -> Self {
        AssetRegistry::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn register(registry: &mut AssetRegistry, path: &str) -> AssetId {
        registry
            .register_with_type(path, crate::asset_type_for_path(path))
            .unwrap()
    }

    #[test]
    fn from_toml_to_toml_round_trip() {
        let toml_str = r#"
schema = 1

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "assets/meshes/hero.glb"
key = "project://assets/meshes/hero.glb"
type_name = "Mesh"
labels = []
"#;
        let registry = AssetRegistry::from_toml(toml_str).expect("parse");
        let serialized = registry.to_toml().expect("serialize");
        let registry2 = AssetRegistry::from_toml(&serialized).expect("re-parse");
        assert_eq!(registry.all_entries(), registry2.all_entries());
    }

    #[test]
    fn register_new_asset_creates_entry_with_unique_id() {
        let mut registry = AssetRegistry::new();
        let id1 = register(&mut registry, "assets/textures/a.png");
        let id2 = register(&mut registry, "assets/textures/b.png");
        assert_ne!(id1, id2);
        assert_eq!(registry.all_entries().len(), 2);
    }

    #[test]
    fn lookup_by_id() {
        let mut registry = AssetRegistry::new();
        let id = register(&mut registry, "assets/meshes/cube.glb");
        let entry = registry.lookup(id).expect("entry missing");
        assert_eq!(entry.id, id);
        assert_eq!(entry.path, "assets/meshes/cube.glb");
    }

    #[test]
    fn lookup_by_path() {
        let mut registry = AssetRegistry::new();
        let id = register(&mut registry, "assets/shaders/pbr.wgsl");
        let entry = registry
            .lookup_by_path("assets/shaders/pbr.wgsl")
            .expect("entry missing");
        assert_eq!(entry.id, id);
    }

    #[test]
    fn register_and_lookup_round_trip() {
        let mut registry = AssetRegistry::new();
        let id = register(&mut registry, "assets/audio/ambient.ogg");
        let by_id = registry.lookup(id).expect("by id");
        let by_path = registry
            .lookup_by_path("assets/audio/ambient.ogg")
            .expect("by path");
        assert_eq!(by_id.id, by_path.id);
        assert_eq!(by_id.path, by_path.path);
    }

    #[test]
    fn remove_reindexes_remaining_id_path_and_key_lookups() {
        let mut registry = AssetRegistry::new();
        let first_id = register(&mut registry, "assets/textures/first.png");
        let removed_id = register(&mut registry, "assets/textures/removed.png");
        let last_id = register(&mut registry, "assets/textures/last.png");

        let removed = registry.remove(removed_id).expect("removed entry");

        assert_eq!(removed.id, removed_id);
        assert_eq!(removed.path, "assets/textures/removed.png");
        assert!(registry.lookup(removed_id).is_none());
        assert!(registry
            .lookup_by_path("assets/textures/removed.png")
            .is_none());
        assert!(registry
            .lookup_by_key(&AssetKey::project("assets/textures/removed.png").unwrap())
            .is_none());

        for (id, path) in [
            (first_id, "assets/textures/first.png"),
            (last_id, "assets/textures/last.png"),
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
                    .lookup_by_key(&AssetKey::project(path).unwrap())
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
        let id1 = register(&mut registry, "assets/textures/rock.png");
        let id2 = register(&mut registry, "assets/textures/rock.png");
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
        register(&mut registry, "assets/a.png");
        register(&mut registry, "assets/b.png");
        register(&mut registry, "assets/c.png");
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
            path: "assets/textures/hero_diffuse.png".to_string(),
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
        let id = register(&mut registry, "assets/textures/rock.png");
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
            .register_with_key_and_type("assets/textures/rock.png", key.clone(), "Texture")
            .unwrap();
        assert_eq!(registry.lookup_by_key(&key).unwrap().id, id);
    }

    #[test]
    fn explicit_id_registration_preserves_package_identity() {
        let mut registry = AssetRegistry::new();
        let key = AssetKey::package("pixel-fx", "effects/bloom.wgsl").unwrap();
        let id = key.deterministic_id();
        let registered = registry
            .register_with_id_key_and_type(
                id,
                "pkg://pixel-fx/effects/bloom.wgsl",
                key.clone(),
                "Shader",
            )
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
            .register_with_key_and_type("assets/textures/rock.png", first_key, "Texture")
            .unwrap();

        let result =
            registry.register_with_key_and_type("assets/textures/rock.png", second_key, "Texture");
        assert!(matches!(
            result,
            Err(AssetRegistryError::InvalidAssetKey(_))
        ));
    }

    #[test]
    fn project_registration_rejects_source_relative_path_alias() {
        let mut registry = AssetRegistry::new();
        let result = registry.register_with_type("textures/rock.png", "Texture");
        assert!(matches!(
            result,
            Err(AssetRegistryError::InvalidAssetKey(_))
        ));
    }

    #[test]
    fn persisted_path_must_match_canonical_key_path() {
        let source = r#"
schema = 1

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "textures/rock.png"
key = "project://assets/textures/rock.png"
type_name = "Texture"
"#;
        assert!(AssetRegistry::from_toml(source).is_err());
    }

    #[test]
    fn noncanonical_registry_key_is_rejected() {
        let toml_str = r#"
schema = 1

[[assets]]
id = "550e8400-e29b-41d4-a716-446655440000"
path = "textures/rock.png"
key = "project://assets/./textures//rock.png"
type_name = "Texture"
"#;
        assert!(AssetRegistry::from_toml(toml_str).is_err());
    }
}
