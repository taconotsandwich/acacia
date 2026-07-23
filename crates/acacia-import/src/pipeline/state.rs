use std::path::Path;

use acacia_asset::{
    read_target_import_manifest, write_target_import_manifest, AssetRegistry, AssetRegistryError,
    ImportManifest, ImportTarget,
};

use super::writer_lease::with_writer_lease;
use super::ImportPipeline;

pub fn write_empty_import_manifest(
    project_root: &Path,
    cache_dir: &Path,
    target: &ImportTarget,
) -> Result<(), AssetRegistryError> {
    with_writer_lease(project_root, || {
        write_target_import_manifest(cache_dir, target, &ImportManifest::new())
    })
}

impl ImportPipeline {
    /// Load the project registry and this pipeline target's manifest. Missing
    /// files represent fresh state.
    pub fn load_state(&mut self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");
        self.ensure_writer_lease_for_registry(&registry_path)?;
        self.registry = match std::fs::read_to_string(&registry_path) {
            Ok(contents) => AssetRegistry::from_toml(&contents)?,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => AssetRegistry::new(),
            Err(error) => return Err(error.into()),
        };
        self.importer_registry.validate_registry(&self.registry)?;

        self.manifest =
            read_target_import_manifest(&self.cache_dir, &self.target)?.unwrap_or_default();
        Ok(())
    }

    /// Save the project registry and this pipeline target's manifest.
    pub fn save_state(&mut self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");
        self.ensure_writer_lease_for_registry(&registry_path)?;
        self.importer_registry.validate_registry(&self.registry)?;
        write_file_atomically(&registry_path, self.registry.to_toml()?.as_bytes())?;
        write_target_import_manifest(&self.cache_dir, &self.target, &self.manifest)?;

        self.finish_writer_batch();
        Ok(())
    }
}

fn write_file_atomically(
    path: &std::path::Path,
    contents: &[u8],
) -> Result<(), AssetRegistryError> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }

    let file_name = path
        .file_name()
        .and_then(|value| value.to_str())
        .unwrap_or("file");
    let tmp_path = path.with_file_name(format!(
        ".{file_name}.{}.tmp",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|duration| duration.as_nanos())
            .unwrap_or_default()
    ));

    match std::fs::write(&tmp_path, contents).and_then(|_| std::fs::rename(&tmp_path, path)) {
        Ok(()) => Ok(()),
        Err(err) => {
            let _ = std::fs::remove_file(tmp_path);
            Err(AssetRegistryError::Io(err))
        }
    }
}
