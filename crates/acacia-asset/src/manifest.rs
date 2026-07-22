use std::collections::HashMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

#[cfg(any(feature = "authoring", test))]
use crate::error::AssetRegistryError;

/// Composite key for a manifest entry. An asset can have one cached artifact
/// per platform profile, so the manifest is keyed by both the asset id and the
/// profile name (`"desktop"`, `"mobile"`, ...).
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub struct ManifestKey {
    pub asset_id: AssetId,
    pub profile_name: String,
}

impl ManifestKey {
    pub fn new(asset_id: AssetId, profile_name: impl Into<String>) -> Self {
        Self {
            asset_id,
            profile_name: profile_name.into(),
        }
    }
}

/// On-disk manifest entry. `input_fingerprint` is the composite hash of:
/// - source bytes
/// - all input-file bytes (siblings declared by the importer + files the
///   importer registers via `ctx.add_input_file`)
/// - importer logic version
/// - platform-profile fingerprint
///
/// Changing any of those forces a reimport on the next run.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ManifestEntry {
    pub asset_id: AssetId,
    /// Platform profile this entry was produced under.
    pub profile_name: String,
    /// Composite input fingerprint.
    pub input_fingerprint: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

#[cfg(any(feature = "authoring", test))]
const MANIFEST_SCHEMA_V1: u32 = 1;

/// Wire format for the sole supported import manifest schema.
#[cfg(any(feature = "authoring", test))]
#[derive(Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct ManifestFile {
    schema: u32,
    entries: Vec<ManifestEntry>,
}

#[derive(Clone)]
pub struct ImportManifest {
    entries: HashMap<ManifestKey, ManifestEntry>,
}

impl ImportManifest {
    pub fn new() -> Self {
        ImportManifest {
            entries: HashMap::new(),
        }
    }

    /// Parse the exact v1 manifest schema.
    #[cfg(any(feature = "authoring", test))]
    pub fn from_toml(s: &str) -> Result<Self, AssetRegistryError> {
        let file: ManifestFile = toml::from_str(s)?;
        if file.schema != MANIFEST_SCHEMA_V1 {
            return Err(AssetRegistryError::UnsupportedSchema {
                kind: "import manifest",
                version: file.schema,
            });
        }
        let mut manifest = ImportManifest::new();
        for mut entry in file.entries {
            if entry.profile_name.is_empty() {
                return Err(AssetRegistryError::Import(
                    "manifest profile_name must not be empty".to_string(),
                ));
            }
            normalize_dependencies(&mut entry.dependencies);
            let key = ManifestKey::new(entry.asset_id, entry.profile_name.clone());
            if manifest.entries.insert(key, entry).is_some() {
                return Err(AssetRegistryError::Duplicate("manifest entry".to_string()));
            }
        }
        Ok(manifest)
    }

    #[cfg(any(feature = "authoring", test))]
    pub fn to_toml(&self) -> Result<String, AssetRegistryError> {
        let mut entries: Vec<ManifestEntry> = self.entries.values().cloned().collect();
        for entry in &mut entries {
            normalize_dependencies(&mut entry.dependencies);
        }
        entries.sort_by(|a, b| {
            a.asset_id
                .to_string()
                .cmp(&b.asset_id.to_string())
                .then_with(|| a.profile_name.cmp(&b.profile_name))
        });
        let file = ManifestFile {
            schema: MANIFEST_SCHEMA_V1,
            entries,
        };
        Ok(toml::to_string(&file)?)
    }

    pub fn update(&mut self, mut entry: ManifestEntry) {
        normalize_dependencies(&mut entry.dependencies);
        let key = ManifestKey::new(entry.asset_id, entry.profile_name.clone());
        self.entries.insert(key, entry);
    }

    pub fn remove_asset(&mut self, id: AssetId) -> Vec<ManifestEntry> {
        let keys: Vec<ManifestKey> = self
            .entries
            .keys()
            .filter(|key| key.asset_id == id)
            .cloned()
            .collect();
        keys.into_iter()
            .filter_map(|key| self.entries.remove(&key))
            .collect()
    }

    /// Look up an entry for a specific profile. Use [`get_any`] when callers
    /// only need any cached entry regardless of profile.
    pub fn get_for_profile(&self, id: AssetId, profile_name: &str) -> Option<&ManifestEntry> {
        let key = ManifestKey::new(id, profile_name);
        self.entries.get(&key)
    }

    /// Look up any entry for the given asset id. Helpful for the common case
    /// where the caller does not know (or care) about the active profile —
    /// e.g. dependent-tracking and cache-file resolution where the caller
    /// just wants "any cached entry for this asset".
    pub fn get(&self, id: AssetId) -> Option<&ManifestEntry> {
        self.get_for_profile(id, "desktop").or_else(|| {
            self.entries
                .iter()
                .find_map(|(k, v)| (k.asset_id == id).then_some(v))
        })
    }

    pub fn needs_reimport(&self, id: AssetId, profile_name: &str, current_fp: &str) -> bool {
        match self.get_for_profile(id, profile_name) {
            None => true,
            Some(entry) => entry.input_fingerprint != current_fp,
        }
    }

    pub fn dependencies_of(&self, id: AssetId) -> Vec<AssetId> {
        self.get(id)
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
        dependents.dedup();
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

    fn make_entry(
        asset_id: AssetId,
        profile_name: &str,
        input_fingerprint: &str,
        deps: Vec<AssetId>,
    ) -> ManifestEntry {
        ManifestEntry {
            asset_id,
            profile_name: profile_name.to_string(),
            input_fingerprint: input_fingerprint.to_string(),
            output_hash: "outputabc".to_string(),
            dependencies: deps,
        }
    }

    #[test]
    fn from_toml_to_toml_round_trip() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{}"
profile_name = "desktop"
input_fingerprint = "abc123"
output_hash = "def456"
dependencies = []
"#,
            id
        );
        let manifest = ImportManifest::from_toml(&toml_str).expect("parse");
        let serialized = manifest.to_toml().expect("serialize");
        let manifest2 = ImportManifest::from_toml(&serialized).expect("re-parse");
        let entry = manifest2
            .get_for_profile(id, "desktop")
            .expect("entry missing");
        assert_eq!(entry.input_fingerprint, "abc123");
    }

    #[test]
    fn needs_reimport_true_when_no_entry() {
        let manifest = ImportManifest::new();
        let id = AssetId::new();
        assert!(manifest.needs_reimport(id, "desktop", "anyhash"));
    }

    #[test]
    fn needs_reimport_true_when_fingerprint_differs() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "desktop", "oldhash", vec![]));
        assert!(manifest.needs_reimport(id, "desktop", "newhash"));
    }

    #[test]
    fn needs_reimport_false_when_fingerprint_matches() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "desktop", "samehash", vec![]));
        assert!(!manifest.needs_reimport(id, "desktop", "samehash"));
    }

    #[test]
    fn needs_reimport_true_when_profile_differs() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "desktop", "samehash", vec![]));
        // Same asset id, same fingerprint, but a different profile — must reimport.
        assert!(manifest.needs_reimport(id, "mobile", "samehash"));
    }

    #[test]
    fn dependents_of_returns_correct_dependents() {
        let mut manifest = ImportManifest::new();
        let dep_id = AssetId::new();
        let a = AssetId::new();
        let b = AssetId::new();
        let c = AssetId::new();
        manifest.update(make_entry(a, "desktop", "h1", vec![dep_id]));
        manifest.update(make_entry(b, "desktop", "h2", vec![dep_id]));
        manifest.update(make_entry(c, "desktop", "h3", vec![]));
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
        manifest.update(make_entry(id, "desktop", "h1", vec![dep_b, dep_a, dep_b]));

        let dependencies = manifest.dependencies_of(id);
        assert_eq!(dependencies.len(), 2);
        assert!(dependencies.contains(&dep_a));
        assert!(dependencies.contains(&dep_b));
    }

    #[test]
    fn update_replaces_existing_entry_for_same_profile() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "desktop", "first", vec![]));
        manifest.update(make_entry(id, "desktop", "second", vec![]));
        let entry = manifest
            .get_for_profile(id, "desktop")
            .expect("entry missing");
        assert_eq!(entry.input_fingerprint, "second");
    }

    #[test]
    fn update_keeps_separate_profiles() {
        let mut manifest = ImportManifest::new();
        let id = AssetId::new();
        manifest.update(make_entry(id, "desktop", "desktop-fp", vec![]));
        manifest.update(make_entry(id, "mobile", "mobile-fp", vec![]));
        assert_eq!(
            manifest
                .get_for_profile(id, "desktop")
                .expect("desktop entry")
                .input_fingerprint,
            "desktop-fp"
        );
        assert_eq!(
            manifest
                .get_for_profile(id, "mobile")
                .expect("mobile entry")
                .input_fingerprint,
            "mobile-fp"
        );
    }

    #[test]
    fn remove_asset_removes_all_profiles_and_preserves_other_assets() {
        let mut manifest = ImportManifest::new();
        let removed_id = AssetId::new();
        let retained_id = AssetId::new();
        manifest.update(make_entry(removed_id, "desktop", "desktop-fp", vec![]));
        manifest.update(make_entry(removed_id, "mobile", "mobile-fp", vec![]));
        manifest.update(make_entry(retained_id, "desktop", "retained-fp", vec![]));

        let removed = manifest.remove_asset(removed_id);

        assert_eq!(removed.len(), 2);
        assert!(removed.iter().all(|entry| entry.asset_id == removed_id));
        assert!(manifest.get_for_profile(removed_id, "desktop").is_none());
        assert!(manifest.get_for_profile(removed_id, "mobile").is_none());
        assert_eq!(
            manifest
                .get_for_profile(retained_id, "desktop")
                .map(|entry| entry.input_fingerprint.as_str()),
            Some("retained-fp")
        );
    }

    #[test]
    fn get_returns_none_for_missing() {
        let manifest = ImportManifest::new();
        let id = AssetId::new();
        assert!(manifest.get_for_profile(id, "desktop").is_none());
    }

    #[test]
    fn empty_manifest_round_trip() {
        let manifest = ImportManifest::new();
        let toml_str = manifest.to_toml().expect("serialize");
        let manifest2 = ImportManifest::from_toml(&toml_str).expect("parse");
        assert_eq!(manifest2.entries.len(), 0);
    }

    #[test]
    fn manifest_without_schema_is_rejected() {
        let id = AssetId::new();
        let schema_less_toml = format!(
            r#"
[[entries]]
asset_id = "{}"
source_hash = "abc123"
output_hash = "def456"
dependencies = []
"#,
            id
        );
        assert!(ImportManifest::from_toml(&schema_less_toml).is_err());
    }

    #[test]
    fn unknown_manifest_fields_are_rejected() {
        let id = AssetId::new();
        let toml_str = format!(
            r#"
schema = 1

[[entries]]
asset_id = "{}"
source_hash = "abc"
output_hash = "def"
"#,
            id
        );
        assert!(ImportManifest::from_toml(&toml_str).is_err());
    }
}
