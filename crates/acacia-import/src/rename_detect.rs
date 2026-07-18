use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{hash_file, AssetRegistry};
use acacia_core::AssetId;

/// Detects file renames and moves by comparing content hashes.
///
/// When a file disappears from its registered path but another file with the
/// same content hash appears at a new path, we consider this a rename/move
/// and update the registry entry rather than treating it as a delete + add.
///
/// Note: Step 1 replaced the manifest's `source_hash` field with a composite
/// `input_fingerprint`, so the detector no longer reads the hash from the
/// manifest. Instead it tracks paths that disappear and lazily probes any new
/// file's hash to find matches. This requires a previous snapshot of source
/// hashes — see [`Self::with_known_hashes`].
pub struct RenameDetector {
    /// Maps content hash -> (asset_id, old_path) for assets whose files are missing.
    missing: HashMap<String, (AssetId, String)>,
}

impl RenameDetector {
    /// Build a detector from a precomputed `path -> hash` snapshot. Use this
    /// when the caller has already hashed every registered source path before
    /// any file disappeared (e.g. by recording hashes at import time).
    pub fn with_known_hashes(
        registry: &AssetRegistry,
        asset_dir: &Path,
        known_hashes: &HashMap<String, String>,
    ) -> Self {
        let mut missing = HashMap::new();
        for entry in registry.all_entries() {
            let Some(source_path) = source_path_from_registry_path(&entry.path) else {
                continue;
            };
            let full_path = asset_dir.join(source_path);
            if !full_path.exists() {
                if let Some(hash) = known_hashes.get(&entry.path) {
                    missing.insert(hash.clone(), (entry.id, entry.path.clone()));
                }
            }
        }
        Self { missing }
    }

    /// Check if a new file at `new_path` matches a previously-missing asset
    /// by content hash. Returns the asset ID and old path if a match is found.
    pub fn check_rename(&self, new_path: &Path) -> Option<(AssetId, String)> {
        let hash = hash_file(new_path).ok()?;
        self.missing.get(&hash).cloned()
    }

    /// Detect all renames in a directory by scanning for new files that match
    /// missing assets. Returns a list of (asset_id, old_path, new_path) tuples.
    pub fn detect_renames(&self, asset_dir: &Path) -> Vec<(AssetId, String, PathBuf)> {
        let mut renames = Vec::new();
        if self.missing.is_empty() {
            return renames;
        }

        if let Ok(files) = collect_files_recursive(asset_dir) {
            for file_path in files {
                let relative = file_path
                    .strip_prefix(asset_dir)
                    .unwrap_or(&file_path)
                    .to_string_lossy()
                    .to_string();
                let registry_path = format!("assets/{relative}");

                // Skip files that are already registered at their current path.
                // Only check files that appear "new".
                if let Some((id, old_path)) = self.check_rename(&file_path) {
                    if old_path != registry_path {
                        renames.push((id, old_path, file_path));
                    }
                }
            }
        }

        renames
    }

    /// Returns true if there are missing assets to check against.
    pub fn has_missing(&self) -> bool {
        !self.missing.is_empty()
    }
}

fn source_path_from_registry_path(path: &str) -> Option<&str> {
    let source_path = path.split_once('#').map(|(path, _)| path).unwrap_or(path);
    source_path.strip_prefix("assets/")
}

fn collect_files_recursive(dir: &Path) -> Result<Vec<PathBuf>, std::io::Error> {
    let mut files = Vec::new();
    collect_inner(dir, &mut files)?;
    Ok(files)
}

fn collect_inner(dir: &Path, files: &mut Vec<PathBuf>) -> Result<(), std::io::Error> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if path.is_dir() {
            collect_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::AssetRegistry;
    use std::fs;

    fn make_temp_dir() -> PathBuf {
        let id = acacia_core::AssetId::new();
        let dir = std::env::temp_dir().join(format!("acacia-rename-test-{}", id));
        fs::create_dir_all(&dir).expect("create temp dir");
        dir
    }

    #[test]
    fn detects_rename_by_content_hash() {
        let asset_dir = make_temp_dir();

        let content = b"unique file content for rename test";
        let content_hash = acacia_asset::hash_bytes(content);

        // Register original path.
        let mut registry = AssetRegistry::new();
        let id = registry
            .register_with_type("assets/original.txt", "TextAsset")
            .unwrap();

        // Record the known hash for the source file.
        let mut known_hashes = HashMap::new();
        known_hashes.insert("assets/original.txt".to_string(), content_hash);

        // The original file is gone, but a renamed version exists.
        let renamed_path = asset_dir.join("moved/renamed.txt");
        fs::create_dir_all(renamed_path.parent().expect("parent")).expect("create moved/");
        fs::write(&renamed_path, content).expect("write renamed");

        let detector = RenameDetector::with_known_hashes(&registry, &asset_dir, &known_hashes);
        assert!(detector.has_missing());
        let _ = id;

        let renames = detector.detect_renames(&asset_dir);
        assert_eq!(renames.len(), 1);
        assert_eq!(renames[0].0, id);
        assert_eq!(renames[0].1, "assets/original.txt");

        fs::remove_dir_all(&asset_dir).ok();
    }

    #[test]
    fn no_false_positives_when_file_exists() {
        let asset_dir = make_temp_dir();

        let content = b"stable content";
        let content_hash = acacia_asset::hash_bytes(content);

        let mut registry = AssetRegistry::new();
        let _id = registry
            .register_with_type("assets/stable.txt", "TextAsset")
            .unwrap();

        // File exists at original path.
        fs::write(asset_dir.join("stable.txt"), content).expect("write stable");

        let mut known_hashes = HashMap::new();
        known_hashes.insert("assets/stable.txt".to_string(), content_hash);

        let detector = RenameDetector::with_known_hashes(&registry, &asset_dir, &known_hashes);
        // File exists, so it should not be in the missing set.
        assert!(!detector.has_missing());

        fs::remove_dir_all(&asset_dir).ok();
    }
}
