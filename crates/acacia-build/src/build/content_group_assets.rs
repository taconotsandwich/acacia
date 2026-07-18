use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::error::BuildError as CliError;

/// Index of cache files by [`AssetId`]. Built with one `read_dir` per
/// profile root so content-group packing does `O(1)` per-asset lookup
/// instead of repeatedly scanning large cache directories.
pub(super) struct CacheFileIndex {
    by_id: std::collections::HashMap<AssetId, PathBuf>,
}

impl CacheFileIndex {
    pub(super) fn build(cache_dir: &Path, primary_profile: &str) -> Result<Self, CliError> {
        let mut roots: Vec<PathBuf> = Vec::new();
        roots.push(cache_dir.join(primary_profile));
        if cache_dir.exists() {
            for entry in std::fs::read_dir(cache_dir)? {
                let entry = entry?;
                if entry.path().is_dir() && entry.file_name() != primary_profile {
                    roots.push(entry.path());
                }
            }
        }
        roots.push(cache_dir.to_path_buf());

        // Profile-precedence: later roots only fill in misses, so the target
        // profile wins. A profile must contain exactly one output per asset.
        let mut by_id: std::collections::HashMap<AssetId, PathBuf> =
            std::collections::HashMap::new();
        for root in roots {
            if !root.exists() {
                continue;
            }
            let read = match std::fs::read_dir(&root) {
                Ok(r) => r,
                Err(_) => continue,
            };
            let mut root_entries: std::collections::HashMap<AssetId, PathBuf> =
                std::collections::HashMap::new();
            for entry in read {
                let Ok(entry) = entry else { continue };
                let path = entry.path();
                if !path.is_file() {
                    continue;
                }
                let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                    continue;
                };
                let Some((id_str, _ext)) = name.split_once('.') else {
                    continue;
                };
                let Ok(id) = id_str.parse::<AssetId>() else {
                    continue;
                };
                if by_id.contains_key(&id) {
                    continue;
                }
                if let Some(existing) = root_entries.insert(id, path.clone()) {
                    return Err(CliError::Other(format!(
                        "asset {id} has multiple cache outputs in '{}': '{}' and '{}'",
                        root.display(),
                        existing.display(),
                        path.display()
                    )));
                }
            }
            for (id, path) in root_entries {
                by_id.entry(id).or_insert(path);
            }
        }
        Ok(CacheFileIndex { by_id })
    }

    pub(super) fn lookup(&self, asset_id: AssetId) -> Option<PathBuf> {
        self.by_id.get(&asset_id).cloned()
    }
}
