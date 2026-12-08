use std::collections::BTreeSet;
use std::path::{Path, PathBuf};

use acacia_asset::{AssetRegistryError, ImportAnalysis, ImportAnalyzeRequest, ImportValidateSettingsRequest};

use crate::{ModelImportCapabilities, ModelSourceDependency, decode_model_import_settings};

/// Collect sorted unique source paths from resolved model source dependencies.
#[must_use]
pub fn unique_dependency_paths(dependencies: Vec<ModelSourceDependency>) -> Vec<PathBuf> {
    dependencies
        .into_iter()
        .map(|dependency| dependency.source_path().to_owned())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect()
}

/// Validate model importer settings against `capabilities`.
pub fn validate_model_settings(
    request: &ImportValidateSettingsRequest,
    capabilities: ModelImportCapabilities,
) -> Result<(), AssetRegistryError> {
    decode_model_import_settings(&request.settings, capabilities)?;
    Ok(())
}

/// Build an [`ImportAnalysis`] populated with resolved source inputs and asset references.
pub fn analyze_model_dependencies(
    algorithm_version: &str,
    request: &ImportAnalyzeRequest,
    capabilities: ModelImportCapabilities,
    resolve_inputs: impl FnOnce(&Path, &Path) -> Result<Vec<PathBuf>, AssetRegistryError>,
) -> Result<ImportAnalysis, AssetRegistryError> {
    let settings = decode_model_import_settings(request.settings(), capabilities)?;
    let source = Path::new(request.source_path());
    Ok(ImportAnalysis::new(algorithm_version)?
        .with_source_inputs(resolve_inputs(source, Path::new(request.asset_root()))?)?
        .with_resolved_asset_references(request, settings.asset_references())?)
}

#[cfg(test)]
#[path = "tests/importer_support/mod.rs"]
mod tests;
