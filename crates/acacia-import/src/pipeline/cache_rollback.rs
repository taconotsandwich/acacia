use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_asset::AssetRegistryError;
use acacia_core::AssetId;

pub(super) struct CacheWriteTransaction {
    cache_dir: PathBuf,
    target_key: String,
    root: PathBuf,
    output_root: PathBuf,
}

impl CacheWriteTransaction {
    pub(super) fn new(cache_dir: &Path, target_key: &str) -> Result<Self, AssetRegistryError> {
        acacia_asset::validate_target_cache_key(target_key)?;
        validate_cache_target_root(cache_dir, target_key)?;
        let root = cache_dir
            .join(".import-staging")
            .join(AssetId::new().to_string());
        let output_root = root.join("outputs");
        std::fs::create_dir_all(&output_root)?;
        Ok(Self {
            cache_dir: cache_dir.to_path_buf(),
            target_key: target_key.to_string(),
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
        let target_relative = relative_path.strip_prefix(&self.target_key).map_err(|_| {
            AssetRegistryError::Import(format!(
                "importer output {} is outside active target '{}'",
                staged_path.display(),
                self.target_key
            ))
        })?;
        if target_relative.as_os_str().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} does not identify an artifact under active target '{}'",
                staged_path.display(),
                self.target_key
            )));
        }
        let metadata = std::fs::symlink_metadata(staged_path)?;
        if !metadata.file_type().is_file() {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} is not a regular file",
                staged_path.display()
            )));
        }
        let resolved_output_root = std::fs::canonicalize(&self.output_root)?;
        let resolved_staged_path = std::fs::canonicalize(staged_path)?;
        if !resolved_staged_path.starts_with(&resolved_output_root) {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} escapes its cache transaction through a symlinked directory",
                staged_path.display()
            )));
        }
        Ok(self.cache_dir.join(relative_path))
    }

    pub(super) fn commit(
        self,
        staged_outputs: &[(PathBuf, PathBuf)],
        stale_outputs: &[PathBuf],
    ) -> Result<(), AssetRegistryError> {
        validate_cache_target_root(&self.cache_dir, &self.target_key)?;
        let backup_root = self.root.join("backups");
        std::fs::create_dir_all(&backup_root)?;

        let final_paths: HashSet<&Path> = staged_outputs
            .iter()
            .map(|(_, final_path)| final_path.as_path())
            .collect();
        for final_path in &final_paths {
            validate_cache_output_path(&self.cache_dir, &self.target_key, final_path)?;
        }
        for stale_path in stale_outputs {
            validate_cache_output_path(&self.cache_dir, &self.target_key, stale_path)?;
        }

        let mut backups = Vec::new();
        let mut committed_paths = Vec::new();
        let mut paths_to_backup: Vec<&Path> = staged_outputs
            .iter()
            .map(|(_, final_path)| final_path.as_path())
            .collect();
        paths_to_backup.extend(
            stale_outputs
                .iter()
                .map(PathBuf::as_path)
                .filter(|path| !final_paths.contains(path)),
        );
        paths_to_backup.sort();
        paths_to_backup.dedup();

        for (index, path) in paths_to_backup.into_iter().enumerate() {
            if !path.exists() {
                continue;
            }
            let backup_path = backup_root.join(index.to_string());
            if let Err(error) = std::fs::rename(path, &backup_path) {
                return Err(cache_commit_error(error, &committed_paths, &backups));
            }
            backups.push((path.to_path_buf(), backup_path));
        }

        for (staged_path, final_path) in staged_outputs {
            if let Some(parent) = final_path.parent() {
                if let Err(error) = std::fs::create_dir_all(parent) {
                    return Err(cache_commit_error(error, &committed_paths, &backups));
                }
            }

            if let Err(error) = std::fs::rename(staged_path, final_path) {
                return Err(cache_commit_error(error, &committed_paths, &backups));
            }
            committed_paths.push(final_path.clone());
        }

        Ok(())
    }
}

fn validate_cache_target_root(
    cache_dir: &Path,
    target_key: &str,
) -> Result<(), AssetRegistryError> {
    let target_dir = cache_dir.join(target_key);
    match std::fs::symlink_metadata(&target_dir) {
        Ok(metadata) if metadata.file_type().is_dir() => Ok(()),
        Ok(_) => Err(AssetRegistryError::Import(format!(
            "active target cache root {} is not a regular directory",
            target_dir.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}

fn validate_cache_output_path(
    cache_dir: &Path,
    target_key: &str,
    output_path: &Path,
) -> Result<(), AssetRegistryError> {
    let target_dir = cache_dir.join(target_key);
    let relative = output_path.strip_prefix(&target_dir).map_err(|_| {
        AssetRegistryError::Import(format!(
            "cache output {} is outside active target {}",
            output_path.display(),
            target_dir.display()
        ))
    })?;
    if relative.as_os_str().is_empty()
        || relative.components().any(|component| {
            !matches!(
                component,
                std::path::Component::Normal(_) | std::path::Component::CurDir
            )
        })
    {
        return Err(AssetRegistryError::Import(format!(
            "cache output {} is not a confined artifact path under {}",
            output_path.display(),
            target_dir.display()
        )));
    }

    if output_path.exists()
        && !std::fs::symlink_metadata(output_path)?
            .file_type()
            .is_file()
    {
        return Err(AssetRegistryError::Import(format!(
            "cache output {} is not a regular artifact file",
            output_path.display()
        )));
    }

    let resolved_cache = std::fs::canonicalize(cache_dir)?;
    let mut existing_ancestor = output_path;
    while !existing_ancestor.exists() {
        existing_ancestor = existing_ancestor.parent().ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "cache output {} has no existing ancestor",
                output_path.display()
            ))
        })?;
    }
    let resolved_ancestor = std::fs::canonicalize(existing_ancestor)?;
    if !resolved_ancestor.starts_with(&resolved_cache) {
        return Err(AssetRegistryError::Import(format!(
            "cache output {} escapes cache root {} through {}",
            output_path.display(),
            cache_dir.display(),
            existing_ancestor.display()
        )));
    }
    Ok(())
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

#[cfg(test)]
mod tests {
    use super::*;

    const TEST_TARGET: &str = "p5_linux-a6_x86_64-rclient-fbc-m4096";

    #[test]
    fn final_path_requires_the_active_target_directory() {
        let cache = tempfile::tempdir().unwrap();
        let transaction = CacheWriteTransaction::new(cache.path(), TEST_TARGET).unwrap();
        let staged = transaction.output_root().join("other-target/artifact.bin");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"mobile").unwrap();

        let error = transaction
            .final_path(&staged)
            .expect_err("cross-target output must fail");
        assert!(error.to_string().contains("outside active target"));
    }

    #[test]
    fn commit_never_treats_a_stale_directory_as_an_artifact() {
        let cache = tempfile::tempdir().unwrap();
        let retained = cache.path().join(TEST_TARGET).join("shared/retained.bin");
        std::fs::create_dir_all(retained.parent().unwrap()).unwrap();
        std::fs::write(&retained, b"retained").unwrap();

        let transaction = CacheWriteTransaction::new(cache.path(), TEST_TARGET).unwrap();
        let staged = transaction.output_root().join(TEST_TARGET).join("new.bin");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"new").unwrap();
        let final_path = transaction.final_path(&staged).unwrap();
        let stale_directory = cache.path().join(TEST_TARGET).join("shared");

        transaction
            .commit(&[(staged, final_path)], &[stale_directory])
            .expect_err("stale directories must not be recursively removed");
        assert_eq!(std::fs::read(retained).unwrap(), b"retained");
    }

    #[cfg(unix)]
    #[test]
    fn final_path_rejects_a_symlinked_staged_output() {
        use std::os::unix::fs::symlink;

        let cache = tempfile::tempdir().unwrap();
        let outside = tempfile::NamedTempFile::new().unwrap();
        let transaction = CacheWriteTransaction::new(cache.path(), TEST_TARGET).unwrap();
        let staged = transaction.output_root().join(TEST_TARGET).join("link.bin");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        symlink(outside.path(), &staged).unwrap();

        let error = transaction
            .final_path(&staged)
            .expect_err("symlinked importer output must fail");
        assert!(error.to_string().contains("not a regular file"));
    }

    #[cfg(unix)]
    #[test]
    fn transaction_rejects_a_symlinked_target_root() {
        use std::os::unix::fs::symlink;

        let cache = tempfile::tempdir().unwrap();
        let target = cache.path().join("target");
        std::fs::create_dir_all(&target).unwrap();
        symlink(&target, cache.path().join(TEST_TARGET)).unwrap();

        let error = CacheWriteTransaction::new(cache.path(), TEST_TARGET)
            .err()
            .expect("symlinked target roots must fail before import execution");
        assert!(error.to_string().contains("not a regular directory"));
    }

    #[cfg(unix)]
    #[test]
    fn final_path_rejects_a_staged_output_through_an_external_symlink_directory() {
        use std::os::unix::fs::symlink;

        let cache = tempfile::tempdir().unwrap();
        let outside = tempfile::tempdir().unwrap();
        let transaction = CacheWriteTransaction::new(cache.path(), TEST_TARGET).unwrap();
        let staged_target = transaction.output_root().join(TEST_TARGET);
        std::fs::create_dir_all(&staged_target).unwrap();
        symlink(outside.path(), staged_target.join("linked")).unwrap();
        let staged = staged_target.join("linked/artifact.bin");
        std::fs::write(&staged, b"outside").unwrap();

        let error = transaction
            .final_path(&staged)
            .expect_err("symlinked staging directories must not escape the transaction");
        assert!(error.to_string().contains("escapes its cache transaction"));
    }
}
