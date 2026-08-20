use std::collections::HashMap;
use std::path::{Path, PathBuf};

use acacia_asset::{hash_file, AssetRegistry, Sha256Digest};
use acacia_core::AssetId;

/// Detects file renames and moves by comparing content hashes.
///
/// When a file disappears from its registered path but another file with the
/// same content hash appears at a new path, we consider this a rename/move
/// and update the registry entry rather than treating it as a delete + add.
///
/// The complete import action includes the exact source key, so it is not a
/// rename index. Callers provide a source-content snapshot captured before a
/// path disappears; new files are then probed against that snapshot.
pub struct RenameDetector {
    /// Maps content hash -> (asset_id, old_path) for assets whose files are missing.
    missing: HashMap<Sha256Digest, (AssetId, String)>,
}

impl RenameDetector {
    /// Build a detector from a precomputed `path -> hash` snapshot. Use this
    /// when the caller has already hashed every registered source path before
    /// any file disappeared (e.g. by recording hashes at import time).
    pub fn with_known_hashes(
        registry: &AssetRegistry,
        asset_dir: &Path,
        known_hashes: &HashMap<String, Sha256Digest>,
    ) -> Self {
        let mut missing = HashMap::new();
        for entry in registry.all_entries() {
            let Some(source_path) = source_path_from_registry_path(entry.path()) else {
                continue;
            };
            let full_path = asset_dir.join(source_path);
            if !full_path.exists() {
                if let Some(hash) = known_hashes.get(entry.path()) {
                    missing.insert(hash.clone(), (entry.id(), entry.path().to_owned()));
                }
            }
        }
        Self { missing }
    }

    /// Check if a new file at `new_path` matches a previously-missing asset
    /// by content hash. Returns the asset ID and old path if a match is found.
    pub fn check_rename(
        &self,
        new_path: &Path,
    ) -> Result<Option<(AssetId, String)>, std::io::Error> {
        let hash = hash_file(new_path)?;
        Ok(self.missing.get(&hash).cloned())
    }

    /// Detect all renames in a directory by scanning for new files that match
    /// missing assets. Returns a list of (asset_id, old_path, new_path) tuples.
    pub fn detect_renames(
        &self,
        asset_dir: &Path,
    ) -> Result<Vec<(AssetId, String, PathBuf)>, std::io::Error> {
        let mut renames = Vec::new();
        if self.missing.is_empty() {
            return Ok(renames);
        }

        for file_path in collect_files_recursive(asset_dir)? {
            let relative = file_path
                .strip_prefix(asset_dir)
                .unwrap_or(&file_path)
                .to_string_lossy()
                .to_string();
            let registry_path = format!("assets/{relative}");

            if let Some((id, old_path)) = self.check_rename(&file_path)? {
                if old_path != registry_path {
                    renames.push((id, old_path, file_path));
                }
            }
        }

        Ok(renames)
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
        if entry.file_type()?.is_dir() {
            collect_inner(&path, files)?;
        } else {
            files.push(path);
        }
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/rename_detect/mod.rs"]
mod tests;
