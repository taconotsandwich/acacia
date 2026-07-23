use std::collections::HashSet;
use std::path::{Path, PathBuf};

use acacia_asset::{target_cache_dir, AssetRegistryError, ImportTarget};
use acacia_core::AssetId;

pub(super) struct CacheWriteTransaction {
    cache_dir: PathBuf,
    target: ImportTarget,
    root: PathBuf,
    output_root: PathBuf,
}

impl CacheWriteTransaction {
    pub(super) fn new(cache_dir: &Path, target: &ImportTarget) -> Result<Self, AssetRegistryError> {
        validate_cache_target_root(cache_dir, target)?;
        let root = cache_dir
            .join(".import-staging")
            .join(AssetId::new().to_string());
        let output_root = root.join("outputs");
        std::fs::create_dir_all(&output_root)?;
        Ok(Self {
            cache_dir: cache_dir.to_path_buf(),
            target: target.clone(),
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
        let staged_target_dir = target_cache_dir(&self.output_root, &self.target);
        let target_relative = staged_path.strip_prefix(&staged_target_dir).map_err(|_| {
            AssetRegistryError::Import(format!(
                "importer output {} is outside active target '{}'",
                staged_path.display(),
                self.target.cache_key()
            ))
        })?;
        if target_relative.as_os_str().is_empty() {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} does not identify an artifact under active target '{}'",
                staged_path.display(),
                self.target.cache_key()
            )));
        }
        if target_relative.starts_with("import.manifest") {
            return Err(AssetRegistryError::Import(format!(
                "importer output {} collides with the active target manifest",
                staged_path.display()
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
        Ok(target_cache_dir(&self.cache_dir, &self.target).join(target_relative))
    }

    pub(super) fn commit(
        self,
        staged_outputs: &[(PathBuf, PathBuf)],
        stale_outputs: &[PathBuf],
    ) -> Result<(), AssetRegistryError> {
        validate_cache_target_root(&self.cache_dir, &self.target)?;
        let backup_root = self.root.join("backups");
        std::fs::create_dir_all(&backup_root)?;

        let final_paths: HashSet<&Path> = staged_outputs
            .iter()
            .map(|(_, final_path)| final_path.as_path())
            .collect();
        for final_path in &final_paths {
            validate_cache_output_path(&self.cache_dir, &self.target, final_path)?;
        }
        for stale_path in stale_outputs {
            validate_cache_output_path(&self.cache_dir, &self.target, stale_path)?;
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
    target: &ImportTarget,
) -> Result<(), AssetRegistryError> {
    let target_dir = target_cache_dir(cache_dir, target);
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
    target: &ImportTarget,
    output_path: &Path,
) -> Result<(), AssetRegistryError> {
    let target_dir = target_cache_dir(cache_dir, target);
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
    if relative.starts_with("import.manifest") {
        return Err(AssetRegistryError::Import(format!(
            "cache output {} collides with the active target manifest",
            output_path.display()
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

    fn test_target() -> ImportTarget {
        ImportTarget::standard("linux", acacia_asset::ImportRole::Client).unwrap()
    }

    #[test]
    fn final_path_requires_the_active_target_directory() {
        let cache = tempfile::tempdir().unwrap();
        let transaction = CacheWriteTransaction::new(cache.path(), &test_target()).unwrap();
        let staged = transaction.output_root().join("other-target/artifact.bin");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"mobile").unwrap();

        let error = transaction
            .final_path(&staged)
            .expect_err("cross-target output must fail");
        assert!(error.to_string().contains("outside active target"));
    }

    #[test]
    fn final_path_reserves_the_target_manifest_namespace() {
        let cache = tempfile::tempdir().unwrap();
        let target = test_target();
        let transaction = CacheWriteTransaction::new(cache.path(), &target).unwrap();
        let staged =
            target_cache_dir(transaction.output_root(), &target).join("import.manifest/artifact");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"artifact").unwrap();

        let error = transaction
            .final_path(&staged)
            .expect_err("target manifest namespace must be reserved");
        assert!(error
            .to_string()
            .contains("collides with the active target manifest"));
    }

    #[test]
    fn commit_never_treats_a_stale_directory_as_an_artifact() {
        let cache = tempfile::tempdir().unwrap();
        let target = test_target();
        let retained = target_cache_dir(cache.path(), &target).join("shared/retained.bin");
        std::fs::create_dir_all(retained.parent().unwrap()).unwrap();
        std::fs::write(&retained, b"retained").unwrap();

        let transaction = CacheWriteTransaction::new(cache.path(), &target).unwrap();
        let staged = target_cache_dir(transaction.output_root(), &target).join("new.bin");
        std::fs::create_dir_all(staged.parent().unwrap()).unwrap();
        std::fs::write(&staged, b"new").unwrap();
        let final_path = transaction.final_path(&staged).unwrap();
        let stale_directory = target_cache_dir(cache.path(), &target).join("shared");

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
        let target = test_target();
        let transaction = CacheWriteTransaction::new(cache.path(), &target).unwrap();
        let staged = target_cache_dir(transaction.output_root(), &target).join("link.bin");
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
        let target = test_target();
        let outside = cache.path().join("target");
        std::fs::create_dir_all(&outside).unwrap();
        symlink(&outside, target_cache_dir(cache.path(), &target)).unwrap();

        let error = CacheWriteTransaction::new(cache.path(), &target)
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
        let target = test_target();
        let transaction = CacheWriteTransaction::new(cache.path(), &target).unwrap();
        let staged_target = target_cache_dir(transaction.output_root(), &target);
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
