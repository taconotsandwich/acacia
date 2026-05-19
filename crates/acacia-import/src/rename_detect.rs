use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{hash_file, AssetRegistry};
use acacia_core::AssetId;

/// Detects file renames and moves by comparing content hashes.
///
/// When a file disappears from its registered path but another file with the
/// same content hash appears at a new path, we consider this a rename/move
/// and update the registry entry rather than treating it as a delete + add.
pub struct RenameDetector {
    /// Maps content hash -> (asset_id, old_path) for assets whose files are missing.
    missing: HashMap<String, (AssetId, String)>,
}

impl RenameDetector {
    /// Scan the registry for missing files and index them by their last known
    /// content hash from the import manifest.
    pub fn scan_missing(
        registry: &AssetRegistry,
        asset_dir: &Path,
        manifest: &acacia_asset::ImportManifest,
    ) -> Self {
        let mut missing = HashMap::new();

        for entry in registry.all_entries() {
            let full_path = asset_dir.join(&entry.path);
            if !full_path.exists() {
                if let Some(manifest_entry) = manifest.get(entry.id) {
                    missing.insert(
                        manifest_entry.source_hash.clone(),
                        (entry.id, entry.path.clone()),
                    );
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

                // Skip files that are already registered at their current path.
                // Only check files that appear "new".
                if let Some((id, old_path)) = self.check_rename(&file_path) {
                    if old_path != relative {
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
    use acacia_asset::{AssetRegistry, ImportManifest, ManifestEntry};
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
        let id = registry.register("original.txt");

        // Record in manifest with content hash.
        let mut manifest = ImportManifest::new();
        manifest.update(ManifestEntry {
            asset_id: id,
            source_hash: content_hash,
            output_hash: "out".to_string(),
            dependencies: vec![],
        });

        // The original file is gone, but a renamed version exists.
        let renamed_path = asset_dir.join("moved/renamed.txt");
        fs::create_dir_all(renamed_path.parent().unwrap()).unwrap();
        fs::write(&renamed_path, content).unwrap();

        let detector = RenameDetector::scan_missing(&registry, &asset_dir, &manifest);
        assert!(detector.has_missing());

        let renames = detector.detect_renames(&asset_dir);
        assert_eq!(renames.len(), 1);
        assert_eq!(renames[0].0, id);
        assert_eq!(renames[0].1, "original.txt");

        fs::remove_dir_all(&asset_dir).ok();
    }

    #[test]
    fn no_false_positives_when_file_exists() {
        let asset_dir = make_temp_dir();

        let content = b"stable content";
        let content_hash = acacia_asset::hash_bytes(content);

        let mut registry = AssetRegistry::new();
        let id = registry.register("stable.txt");

        // File exists at original path.
        fs::write(asset_dir.join("stable.txt"), content).unwrap();

        let mut manifest = ImportManifest::new();
        manifest.update(ManifestEntry {
            asset_id: id,
            source_hash: content_hash,
            output_hash: "out".to_string(),
            dependencies: vec![],
        });

        let detector = RenameDetector::scan_missing(&registry, &asset_dir, &manifest);
        // File exists, so it should not be in the missing set.
        assert!(!detector.has_missing());

        fs::remove_dir_all(&asset_dir).ok();
    }
}
