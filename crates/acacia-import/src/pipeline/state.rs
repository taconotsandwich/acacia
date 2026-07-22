use std::path::Path;

use acacia_asset::{AssetRegistry, AssetRegistryError, ImportManifest};

use super::ImportPipeline;

impl ImportPipeline {
    /// Load registry from `{project}/assets.registry` and manifest from
    /// `{cache_dir}/import.manifest`. Missing files represent fresh state;
    /// Incompatible generated manifests clear the generated cache and rebuild.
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
        acacia_asset::validate_profile_cache_key(&self.active_profile.name)?;
        if registry_path.exists() {
            let contents = std::fs::read_to_string(registry_path)?;
            self.registry = AssetRegistry::from_toml(&contents)?;
        }

        if manifest_path.exists() {
            let contents = std::fs::read_to_string(manifest_path)?;
            match ImportManifest::from_toml(&contents) {
                Ok(manifest) => self.manifest = manifest,
                Err(AssetRegistryError::UnsupportedSchema {
                    kind: "import manifest",
                    ..
                }) => {
                    self.manifest = ImportManifest::new();
                    clear_generated_cache(manifest_path, &self.active_profile.name)?;
                }
                Err(error) => return Err(error),
            }
        }
        Ok(())
    }

    pub fn save_state_to_paths(
        &self,
        registry_path: &Path,
        manifest_path: &Path,
    ) -> Result<(), AssetRegistryError> {
        acacia_asset::validate_profile_cache_key(&self.active_profile.name)?;
        write_file_atomically(registry_path, self.registry.to_toml()?.as_bytes())?;
        write_file_atomically(manifest_path, self.manifest.to_toml()?.as_bytes())?;

        Ok(())
    }
}

fn clear_generated_cache(
    manifest_path: &Path,
    profile_name: &str,
) -> Result<(), AssetRegistryError> {
    let cache_root = manifest_path.parent().unwrap_or(Path::new("."));
    let profile_dir = cache_root.join(profile_name);
    if profile_dir.is_dir() {
        std::fs::remove_dir_all(profile_dir)?;
    }
    let staging_dir = cache_root.join(".import-staging");
    if staging_dir.is_dir() {
        std::fs::remove_dir_all(staging_dir)?;
    }
    if manifest_path.is_file() {
        std::fs::remove_file(manifest_path)?;
    }
    Ok(())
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
