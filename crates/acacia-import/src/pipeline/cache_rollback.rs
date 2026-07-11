use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;

pub(super) struct CacheWriteTransaction {
    cache_dir: PathBuf,
    root: PathBuf,
    output_root: PathBuf,
}

impl CacheWriteTransaction {
    pub(super) fn new(cache_dir: &Path) -> Result<Self, AssetRegistryError> {
        let root = cache_dir
            .join(".import-staging")
            .join(AssetId::new().to_string());
        let output_root = root.join("outputs");
        std::fs::create_dir_all(&output_root)?;
        Ok(Self {
            cache_dir: cache_dir.to_path_buf(),
            root,
            output_root,
        })
    }

    pub(super) fn output_root(&self) -> &Path {
        &self.output_root
    }

    pub(super) fn final_path(&self, staged_path: &Path) -> Result<PathBuf, AssetRegistryError> {
        let relative_path = staged_path.strip_prefix(&self.output_root).map_err(|_| {
            AssetRegistryError::Import(format!(
                "importer output {} is outside its cache transaction",
                staged_path.display()
            ))
        })?;
        if relative_path.components().any(|component| {
            !matches!(
                component,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        }) {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} has an invalid cache-relative path",
                staged_path.display()
            )));
        }
        Ok(self.cache_dir.join(relative_path))
    }

    pub(super) fn commit(
        self,
        staged_outputs: &[(PathBuf, PathBuf)],
    ) -> Result<(), AssetRegistryError> {
        let backup_root = self.root.join("backups");
        std::fs::create_dir_all(&backup_root)?;

        let mut backups = Vec::new();
        let mut committed_paths = Vec::new();
        for (index, (staged_path, final_path)) in staged_outputs.iter().enumerate() {
            if let Some(parent) = final_path.parent() {
                if let Err(error) = std::fs::create_dir_all(parent) {
                    return Err(cache_commit_error(error, &committed_paths, &backups));
                }
            }

            if final_path.exists() {
                let backup_path = backup_root.join(index.to_string());
                if let Err(error) = std::fs::rename(final_path, &backup_path) {
                    return Err(cache_commit_error(error, &committed_paths, &backups));
                }
                backups.push((final_path.clone(), backup_path));
            }

            if let Err(error) = std::fs::rename(staged_path, final_path) {
                return Err(cache_commit_error(error, &committed_paths, &backups));
            }
            committed_paths.push(final_path.clone());
        }

        Ok(())
    }
}

impl Drop for CacheWriteTransaction {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
        if let Some(staging_root) = self.root.parent() {
            let _ = std::fs::remove_dir(staging_root);
        }
    }
}

fn cache_commit_error(
    commit_error: std::io::Error,
    committed_paths: &[PathBuf],
    backups: &[(PathBuf, PathBuf)],
) -> AssetRegistryError {
    match restore_cache_outputs(committed_paths, backups) {
        Ok(()) => commit_error.into(),
        Err(rollback_error) => AssetRegistryError::Import(format!(
            "cache commit failed ({commit_error}) and rollback failed ({rollback_error})"
        )),
    }
}

fn restore_cache_outputs(
    committed_paths: &[PathBuf],
    backups: &[(PathBuf, PathBuf)],
) -> std::io::Result<()> {
    let mut first_error = None;
    for path in committed_paths.iter().rev() {
        if let Err(error) = remove_path(path) {
            first_error.get_or_insert(error);
        }
    }
    for (final_path, backup_path) in backups.iter().rev() {
        if let Err(error) = std::fs::rename(backup_path, final_path) {
            first_error.get_or_insert(error);
        }
    }
    first_error.map_or(Ok(()), Err)
}

fn remove_path(path: &Path) -> std::io::Result<()> {
    if path.is_dir() {
        std::fs::remove_dir_all(path)
    } else {
        std::fs::remove_file(path)
    }
}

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

pub(super) fn remove_asset_cache_files(cache_dir: &Path, asset_ids: &HashSet<AssetId>) {
    if asset_ids.is_empty() {
        return;
    }
    let id_stems: HashSet<String> = asset_ids.iter().map(ToString::to_string).collect();
    let Ok(paths) = snapshot_cache_files(cache_dir) else {
        return;
    };
    for path in paths {
        if !path.is_file() {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
            continue;
        };
        if id_stems.contains(stem) {
            let _ = std::fs::remove_file(path);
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
