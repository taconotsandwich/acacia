use std::path::{Path, PathBuf};

use acacia_core::AssetId;

use crate::{
    target_cache_dir, target_import_manifest_path, AssetRegistryError, ImportManifest, ImportTarget,
};

pub fn read_target_import_manifest(
    cache_root: &Path,
    target: &ImportTarget,
) -> Result<Option<ImportManifest>, AssetRegistryError> {
    let Some(target_dir) = existing_target_cache_dir(cache_root, target)? else {
        return Ok(None);
    };
    let manifest_path = target_import_manifest_path(cache_root, target);
    let metadata = match std::fs::symlink_metadata(&manifest_path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !metadata.file_type().is_file() {
        return Err(AssetRegistryError::Import(format!(
            "target import manifest {} is not a regular file",
            manifest_path.display()
        )));
    }
    let resolved_manifest = std::fs::canonicalize(&manifest_path)?;
    let resolved_target = std::fs::canonicalize(target_dir)?;
    if resolved_manifest.parent() != Some(resolved_target.as_path()) {
        return Err(AssetRegistryError::Import(format!(
            "target import manifest {} escapes target cache directory {}",
            manifest_path.display(),
            resolved_target.display()
        )));
    }
    let source = std::fs::read_to_string(resolved_manifest)?;
    Ok(Some(ImportManifest::from_toml(&source)?))
}

pub fn write_target_import_manifest(
    cache_root: &Path,
    target: &ImportTarget,
    manifest: &ImportManifest,
) -> Result<(), AssetRegistryError> {
    create_target_cache_dir(cache_root, target)?;
    let manifest_path = target_import_manifest_path(cache_root, target);
    reject_non_regular_manifest_path(&manifest_path)?;
    let temporary_path =
        manifest_path.with_file_name(format!(".import.manifest.{}.tmp", AssetId::new()));
    let result: Result<(), AssetRegistryError> = (|| {
        use std::io::Write;

        let mut temporary = std::fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&temporary_path)?;
        temporary.write_all(manifest.to_toml()?.as_bytes())?;
        temporary.sync_all()?;
        existing_target_cache_dir(cache_root, target)?.ok_or_else(|| {
            AssetRegistryError::Import(format!(
                "target cache directory disappeared before writing {}",
                manifest_path.display()
            ))
        })?;
        reject_non_regular_manifest_path(&manifest_path)?;
        std::fs::rename(&temporary_path, &manifest_path)?;
        Ok(())
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&temporary_path);
    }
    result
}

fn create_target_cache_dir(
    cache_root: &Path,
    target: &ImportTarget,
) -> Result<PathBuf, AssetRegistryError> {
    std::fs::create_dir_all(cache_root)?;
    let target_dir = target_cache_dir(cache_root, target);
    match std::fs::symlink_metadata(&target_dir) {
        Ok(_) => {}
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
            std::fs::create_dir(&target_dir)?;
        }
        Err(error) => return Err(error.into()),
    }
    existing_target_cache_dir(cache_root, target)?.ok_or_else(|| {
        AssetRegistryError::Import(format!(
            "target cache directory {} was not created",
            target_dir.display()
        ))
    })
}

fn existing_target_cache_dir(
    cache_root: &Path,
    target: &ImportTarget,
) -> Result<Option<PathBuf>, AssetRegistryError> {
    let root_metadata = match std::fs::metadata(cache_root) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !root_metadata.is_dir() {
        return Err(AssetRegistryError::Import(format!(
            "import cache root {} is not a directory",
            cache_root.display()
        )));
    }
    let target_dir = target_cache_dir(cache_root, target);
    let target_metadata = match std::fs::symlink_metadata(&target_dir) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error.into()),
    };
    if !target_metadata.file_type().is_dir() {
        return Err(AssetRegistryError::Import(format!(
            "target cache directory {} is not a regular directory",
            target_dir.display()
        )));
    }
    let resolved_root = std::fs::canonicalize(cache_root)?;
    let resolved_target = std::fs::canonicalize(&target_dir)?;
    if !resolved_target.starts_with(&resolved_root) {
        return Err(AssetRegistryError::Import(format!(
            "target cache directory {} escapes import cache root {}",
            target_dir.display(),
            resolved_root.display()
        )));
    }
    Ok(Some(target_dir))
}

fn reject_non_regular_manifest_path(path: &Path) -> Result<(), AssetRegistryError> {
    match std::fs::symlink_metadata(path) {
        Ok(metadata) if metadata.file_type().is_file() => Ok(()),
        Ok(_) => Err(AssetRegistryError::Import(format!(
            "target import manifest {} is not a regular file",
            path.display()
        ))),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error.into()),
    }
}
