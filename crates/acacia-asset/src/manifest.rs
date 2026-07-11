use std::collections::HashMap;

use acacia_core::AssetId;
use serde::{Deserialize, Serialize};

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
pub struct ManifestEntry {
    pub asset_id: AssetId,
    /// Platform profile this entry was produced under. Defaults to `"desktop"`
    /// when deserializing entries from older schemas that did not record it.
    #[serde(default = "default_profile_name")]
    pub profile_name: String,
    /// Composite input fingerprint. Persisted as `input_fingerprint`; the
    /// legacy `source_hash` field (Step 0 schema) is deliberately not read,
    /// so any manifest written before this change is treated as a cache
    /// miss and reimports cleanly on the next run.
    pub input_fingerprint: String,
    pub output_hash: String,
    pub dependencies: Vec<AssetId>,
}

fn default_profile_name() -> String {
    "desktop".to_string()
}

/// Wire format for the manifest file. The legacy schema is captured in
/// [`LegacyManifestFile`] so the loader can detect old entries — they are
/// dropped rather than migrated, forcing a clean reimport.
#[derive(Debug, Serialize, Deserialize)]
struct ManifestFile {
    #[serde(default)]
    entries: Vec<ManifestEntry>,
}

/// Pre-Step-1 manifest schema. Detected by the presence of `source_hash` in
/// entries; entries are not migrated because the old schema did not record a
/// profile name nor a composite fingerprint, so the cleanest path is to drop
/// them and let the pipeline reimport each asset on next run.
///
/// The fields are only used as a parse-target — we drop the result entirely —
/// so the dead-code lint is suppressed.
#[allow(dead_code)] // Used solely to validate that the legacy schema parses.
#[derive(Debug, Deserialize)]
struct LegacyManifestFile {
    #[serde(default)]
    entries: Vec<LegacyManifestEntry>,
}

#[allow(dead_code)] // Fields are inspected only at deserialization time; we drop these entries.
#[derive(Debug, Deserialize)]
struct LegacyManifestEntry {
    asset_id: AssetId,
    source_hash: String,
    output_hash: String,
    #[serde(default)]
    dependencies: Vec<AssetId>,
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

    /// Parse a manifest from TOML. Entries written under the Step-0 schema
    /// (with `source_hash` and no `profile_name` / `input_fingerprint`) are
    /// treated as cache misses: they are silently dropped, which means the
    /// pipeline will reimport them next run. This is the documented migration
    /// path — losing cached artifacts is acceptable because the source files
    /// are still on disk.
    pub fn from_toml(s: &str) -> Result<Self, AssetRegistryError> {
        // Try the current schema first.
        if let Ok(file) = toml::from_str::<ManifestFile>(s) {
            // Differentiate "current schema, valid entries" from "current
            // schema parsed but entries were actually legacy". An entry that
            // round-trips through `ManifestFile` will already carry an
            // `input_fingerprint` field, so if the source has `source_hash`
            // anywhere, fall through to the legacy path.
            if !s.contains("source_hash") {
                let mut manifest = ImportManifest::new();
                for mut entry in file.entries {
                    normalize_dependencies(&mut entry.dependencies);
                    let key = ManifestKey::new(entry.asset_id, entry.profile_name.clone());
                    if manifest.entries.insert(key, entry).is_some() {
                        return Err(AssetRegistryError::Duplicate("manifest entry".to_string()));
                    }
                }
                return Ok(manifest);
            }
        }

        // Legacy schema: drop everything, force reimport on next run.
        let _ = toml::from_str::<LegacyManifestFile>(s).map_err(AssetRegistryError::Toml)?;
        Ok(ImportManifest::new())
    }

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
        let file = ManifestFile { entries };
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
    fn legacy_manifest_treated_as_miss() {
        let id = AssetId::new();
        let legacy_toml = format!(
            r#"
[[entries]]
asset_id = "{}"
source_hash = "abc123"
output_hash = "def456"
dependencies = []
"#,
            id
        );
        let manifest = ImportManifest::from_toml(&legacy_toml).expect("legacy parse");
        assert!(
            manifest.get_for_profile(id, "desktop").is_none(),
            "legacy entries must be dropped so the pipeline reimports them"
        );
        assert!(manifest.needs_reimport(id, "desktop", "any-fingerprint"));
    }

    #[test]
    fn legacy_mixed_with_current_treated_as_miss() {
        // If the file looks like it has the legacy `source_hash` anywhere,
        // we err on the side of dropping all entries.
        let id = AssetId::new();
        let toml_str = format!(
            r#"
[[entries]]
asset_id = "{}"
source_hash = "abc"
output_hash = "def"
"#,
            id
        );
        let manifest = ImportManifest::from_toml(&toml_str).expect("parse");
        assert_eq!(manifest.entries.len(), 0);
    }
}
