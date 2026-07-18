use std::path::{Path, PathBuf};

use crate::catalog_hash;
use crate::managed::managed_engine_package_defines;
use crate::resolution::ResolvedEnginePackages;

pub const EDITOR_BUILD_MANIFEST_SCHEMA_V1: u32 = 1;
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
pub enum EditorPackageBuildManifestV1ParseError {
    #[error("invalid editor package build manifest JSON: {0}")]
    InvalidJson(#[from] serde_json::Error),
    #[error("editor package build manifest uses schema {actual}; expected v1")]
    UnsupportedSchema { actual: u32 },
}

pub fn parse_editor_package_build_manifest_v1(
    text: &str,
) -> Result<EditorPackageBuildManifest, EditorPackageBuildManifestV1ParseError> {
    let manifest: EditorPackageBuildManifest = serde_json::from_str(text)?;
    if manifest.schema != EDITOR_BUILD_MANIFEST_SCHEMA_V1 {
        return Err(EditorPackageBuildManifestV1ParseError::UnsupportedSchema {
            actual: manifest.schema,
        });
    }
    Ok(manifest)
}

impl EditorPackageBuildManifest {
    pub fn new(mode: impl Into<String>, packages: &ResolvedEnginePackages) -> Self {
        Self {
            schema: EDITOR_BUILD_MANIFEST_SCHEMA_V1,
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
        packages
            .enabled()
            .iter()
            .filter(|package| !self.enabled.iter().any(|enabled| enabled == *package))
            .cloned()
            .collect()
    }
}

pub fn editor_package_manifest_candidates_from_executable(executable: &Path) -> Vec<PathBuf> {
    let mut candidates = Vec::new();
    if let Some(macos_dir) = executable.parent() {
        if macos_dir.file_name().and_then(|name| name.to_str()) == Some("MacOS") {
            if let Some(contents_dir) = macos_dir.parent() {
                candidates.push(
                    contents_dir
                        .join("Resources")
                        .join(EDITOR_BUILD_MANIFEST_FILE),
                );
            }
        }
        candidates.push(macos_dir.join(EDITOR_BUILD_MANIFEST_FILE));
    }
    candidates
}
