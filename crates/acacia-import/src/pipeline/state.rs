use std::path::Path;

use acacia_asset::{AssetRegistry, AssetRegistryError, ImportManifest};

use super::ImportPipeline;

impl ImportPipeline {
    /// Load registry from `{project}/assets.registry` and manifest from
    /// `{cache_dir}/import.manifest`. Missing files are silently ignored
    /// (fresh project starts with empty state). Manifests written under the
    /// pre-Step-1 schema (with `source_hash`) are treated as cache misses -
    /// see [`ImportManifest::from_toml`].
    pub fn load_state(&mut self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");
        let manifest_path = self.cache_dir.join("import.manifest");

        self.load_state_from_paths(&registry_path, &manifest_path)
    }

    /// Save registry to `{project}/assets.registry` and manifest to
    /// `{cache_dir}/import.manifest`.
    pub fn save_state(&self) -> Result<(), AssetRegistryError> {
        let registry_path = self
            .asset_dir
            .parent()
            .unwrap_or(&self.asset_dir)
            .join("assets.registry");
        let manifest_path = self.cache_dir.join("import.manifest");

        self.save_state_to_paths(&registry_path, &manifest_path)
    }

    pub fn load_state_from_paths(
        &mut self,
        registry_path: &Path,
        manifest_path: &Path,
    ) -> Result<(), AssetRegistryError> {
        if registry_path.exists() {
            let contents = std::fs::read_to_string(registry_path)?;
            match AssetRegistry::from_toml(&contents) {
                Ok(registry) => self.registry = registry,
                Err(AssetRegistryError::Toml(_)) => {}
                Err(e) => return Err(e),
            }
        }

        if manifest_path.exists() {
            let contents = std::fs::read_to_string(manifest_path)?;
            match ImportManifest::from_toml(&contents) {
                Ok(manifest) => self.manifest = manifest,
                Err(AssetRegistryError::Toml(_)) => {}
                Err(e) => return Err(e),
            }
        }
        Ok(())
    }

    pub fn save_state_to_paths(
        &self,
        registry_path: &Path,
        manifest_path: &Path,
    ) -> Result<(), AssetRegistryError> {
        write_file_atomically(registry_path, self.registry.to_toml()?.as_bytes())?;
        write_file_atomically(manifest_path, self.manifest.to_toml()?.as_bytes())?;

        Ok(())
    }
}

fn write_file_atomically(path: &Path, contents: &[u8]) -> Result<(), AssetRegistryError> {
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
