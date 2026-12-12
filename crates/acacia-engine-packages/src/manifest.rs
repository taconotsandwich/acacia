use crate::catalog_hash;
use crate::managed::managed_engine_package_defines;
use crate::resolution::ResolvedEnginePackages;

pub const EDITOR_BUILD_MANIFEST_SCHEMA: u32 = 0;
pub const EDITOR_BUILD_MANIFEST_FILE: &str = "editor-package-build.json";

#[derive(Debug, Clone, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct EditorPackageBuildManifest {
    pub schema: u32,
    pub mode: String,
    pub requested: Vec<String>,
    pub enabled: Vec<String>,
    pub managed_defines: String,
    pub catalog_hash: String,
}

#[derive(Debug, thiserror::Error)]
pub enum EditorPackageBuildManifestParseError {
    #[error("invalid editor package build manifest JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("editor package build manifest uses schema {actual}; expected {EDITOR_BUILD_MANIFEST_SCHEMA}")]
    UnsupportedSchema { actual: u32 },
}

pub fn parse_editor_package_build_manifest(
    text: &str,
) -> Result<EditorPackageBuildManifest, EditorPackageBuildManifestParseError> {
    let manifest: EditorPackageBuildManifest = serde_json::from_str(text)?;
    if manifest.schema != EDITOR_BUILD_MANIFEST_SCHEMA {
        return Err(EditorPackageBuildManifestParseError::UnsupportedSchema {
            actual: manifest.schema,
        });
    }
    Ok(manifest)
}

impl EditorPackageBuildManifest {
    pub fn new(mode: impl Into<String>, packages: &ResolvedEnginePackages) -> Self {
        Self {
            schema: EDITOR_BUILD_MANIFEST_SCHEMA,
            mode: mode.into(),
            requested: packages.requested().to_vec(),
            enabled: packages.enabled().to_vec(),
            managed_defines: managed_engine_package_defines(packages),
            catalog_hash: catalog_hash(),
        }
    }

    pub fn supports(&self, packages: &ResolvedEnginePackages) -> bool {
        packages
            .enabled()
            .iter()
            .all(|package| self.enabled.iter().any(|enabled| enabled == package))
    }

    pub fn missing_packages(&self, packages: &ResolvedEnginePackages) -> Vec<String> {
        self.missing_packages_for_ids(packages.enabled())
    }

    pub fn missing_packages_for_ids(&self, enabled: &[String]) -> Vec<String> {
        enabled
            .iter()
            .filter(|package| !self.enabled.iter().any(|supported| supported == *package))
            .cloned()
            .collect()
    }
}
