use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;

pub(super) fn snapshot_cache_files(
    cache_dir: &Path,
) -> Result<HashSet<PathBuf>, AssetRegistryError> {
    if !cache_dir.exists() {
        return Ok(HashSet::new());
    }

    let mut files = HashSet::new();
    snapshot_cache_files_inner(cache_dir, &mut files)?;
    Ok(files)
}

pub(super) fn cleanup_new_cache_files(cache_dir: &Path, before_files: &HashSet<PathBuf>) {
    let Ok(current_files) = snapshot_cache_files(cache_dir) else {
        return;
    };

    let mut new_paths = current_files
        .into_iter()
        .filter(|path| !before_files.contains(path))
        .collect::<Vec<_>>();
    new_paths.sort_by_key(|path| std::cmp::Reverse(path.components().count()));

    for path in new_paths {
        if path.is_dir() {
            let _ = std::fs::remove_dir(&path);
        } else {
            let _ = std::fs::remove_file(&path);
        }
    }
}

fn snapshot_cache_files_inner(
    dir: &Path,
    paths: &mut HashSet<PathBuf>,
) -> Result<(), AssetRegistryError> {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        paths.insert(path.clone());
        if path.is_dir() {
            snapshot_cache_files_inner(&path, paths)?;
        }
    }
    Ok(())
}
