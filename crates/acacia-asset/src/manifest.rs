use std::collections::HashMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

use crate::error::AssetRegistryError;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ManifestEntry {
    pub asset_id: AssetId,
    pub source_hash: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

#[derive(Debug, Serialize, Deserialize)]
struct ManifestFile {
    entries: Vec<ManifestEntry>,
}

pub struct ImportManifest {
    entries: HashMap<AssetId, ManifestEntry>,
}

impl ImportManifest {
    pub fn new() -> Self {
        ImportManifest {
            entries: HashMap::new(),
        }
    }

    pub fn from_toml(s: &str) -> Result<Self, AssetRegistryError> {
        let file: ManifestFile = toml::from_str(s)?;
        let mut manifest = ImportManifest::new();
        for mut entry in file.entries {
            normalize_dependencies(&mut entry.dependencies);
            if manifest.entries.insert(entry.asset_id, entry).is_some() {
                return Err(AssetRegistryError::Duplicate("manifest entry".to_string()));
            }
        }
        Ok(manifest)
    }

    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        let mut entries: Vec<ManifestEntry> = self.entries.values().cloned().collect();
        for entry in &mut entries {
            normalize_dependencies(&mut entry.dependencies);
        }
        entries.sort_by_key(|entry| entry.asset_id.to_string());
        let file = ManifestFile { entries };
        Ok(toml::to_string(&file)?)
    }

    pub fn update(&mut self, mut entry: ManifestEntry) {
        normalize_dependencies(&mut entry.dependencies);
        self.entries.insert(entry.asset_id, entry);
    }

    pub fn get(&self, id: AssetId) -> Option<&ManifestEntry> {
        self.entries.get(&id)
    }

    pub fn needs_reimport(&self, id: AssetId, current_hash: &str) -> bool {
        match self.entries.get(&id) {
            None => true,
            Some(entry) => entry.source_hash != current_hash,
        }
    }

    pub fn dependencies_of(&self, id: AssetId) -> Vec<AssetId> {
        self.entries
            .get(&id)
            .map(|entry| entry.dependencies.clone())
            .unwrap_or_default()
    }

    pub fn dependents_of(&self, id: AssetId) -> Vec<AssetId> {
        let mut dependents: Vec<AssetId> = self
            .entries
            .values()
            .filter(|e| e.dependencies.contains(&id))
            .map(|e| e.asset_id)
            .collect();
        dependents.sort_by_key(|id| id.to_string());
        dependents
    }
}

fn normalize_dependencies(dependencies: &mut Vec<AssetId>) {
    dependencies.sort_by_key(|id| id.to_string());
    dependencies.dedup();
}

impl Default for ImportManifest {
    fn default() -> Self {
        ImportManifest::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_entry(asset_id: AssetId, source_hash: &str, deps: Vec<AssetId>) -> ManifestEntry {
        ManifestEntry {
            asset_id,
            source_hash: source_hash.to_string(),
            output_hash: "outputabc".to_string(),
            dependencies: deps,
        }
    }

    #[test]
    fn from_toml_to_toml_round_trip() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{}"
source_hash = "abc123"
output_hash = "def456"
dependencies = []
"#,
            id
        );
        let manifest = ImportManifest::from_toml(&toml_str).expect("parse");
        let serialized = manifest.to_toml().expect("serialize");
        let manifest2 = ImportManifest::from_toml(&serialized).expect("re-parse");
        let entry = manifest2.get(id).expect("entry missing");
        assert_eq!(entry.source_hash, "abc123");
    }

    #[test]
    fn needs_reimport_true_when_no_entry() {
        let manifest = ImportManifest::new();
        let id = AssetId::new();
        assert!(manifest.needs_reimport(id, "anyhash"));
    }

    #[test]
    fn needs_reimport_true_when_hash_differs() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "oldhash", vec![]));
        assert!(manifest.needs_reimport(id, "newhash"));
    }

    #[test]
    fn needs_reimport_false_when_hash_matches() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "samehash", vec![]));
        assert!(!manifest.needs_reimport(id, "samehash"));
    }

    #[test]
    fn dependents_of_returns_correct_dependents() {
        let mut manifest = ImportManifest::new();
        let dep_id = AssetId::new();
        let a = AssetId::new();
        let b = AssetId::new();
        let c = AssetId::new();
        manifest.update(make_entry(a, "h1", vec![dep_id]));
        manifest.update(make_entry(b, "h2", vec![dep_id]));
        manifest.update(make_entry(c, "h3", vec![]));
        let mut dependents = manifest.dependents_of(dep_id);
        dependents.sort_by_key(|id| id.to_string());
        assert_eq!(dependents.len(), 2);
        assert!(dependents.contains(&a));
        assert!(dependents.contains(&b));
        assert!(!dependents.contains(&c));
    }

    #[test]
    fn dependencies_of_returns_canonical_dependencies() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        let dep_a = AssetId::new();
        let dep_b = AssetId::new();
        manifest.update(make_entry(id, "h1", vec![dep_b, dep_a, dep_b]));

        let dependencies = manifest.dependencies_of(id);
        assert_eq!(dependencies.len(), 2);
        assert!(dependencies.contains(&dep_a));
        assert!(dependencies.contains(&dep_b));
    }

    #[test]
    fn update_replaces_existing_entry() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "first", vec![]));
        manifest.update(make_entry(id, "second", vec![]));
        let entry = manifest.get(id).expect("entry missing");
        assert_eq!(entry.source_hash, "second");
    }

    #[test]
    fn get_returns_none_for_missing() {
        let manifest = ImportManifest::new();
        let id = AssetId::new();
        assert!(manifest.get(id).is_none());
    }

    #[test]
    fn empty_manifest_round_trip() {
        let manifest = ImportManifest::new();
        let toml_str = manifest.to_toml().expect("serialize");
        let manifest2 = ImportManifest::from_toml(&toml_str).expect("parse");
        assert_eq!(manifest2.entries.len(), 0);
    }
}
