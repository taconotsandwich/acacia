use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_core::Asset;
use acacia_light3d::{ProbeVolumeData, ReflectionProbeData};
use std::{fs, path::Path};

/// Publishes native bake outputs through the normal typed asset catalog.
pub struct BakedLightingImporter;

impl Importer for BakedLightingImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "baked-lighting",
            "native-lighting",
            "acacia-rendering3d",
            ["cube", "probes"],
            ImportStage::Source,
        )
    }
    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }
    fn analyze(
        &self,
        _: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }
    fn execute(
        &self,
        request: &ImportExecuteRequest,
        _: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(request.source_path());
        let bytes = fs::read(source)?;
        let invalid = |reason: &str| {
            AssetRegistryError::Import(format!("invalid baked lighting asset: {reason}"))
        };
        let type_name = match source.extension().and_then(|extension| extension.to_str()) {
            Some("cube") => {
                ReflectionProbeData::decode(&bytes).map_err(invalid)?;
                ReflectionProbeData::TYPE_NAME
            }
            Some("probes") => {
                ProbeVolumeData::decode(&bytes).map_err(invalid)?;
                ProbeVolumeData::TYPE_NAME
            }
            _ => return Err(invalid("unsupported native extension")),
        };
        let output = request.output_path(request.asset_id());
        if let Some(parent) = Path::new(&output).parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(&output, bytes)?;
        Ok(ImportResult::single(
            request.asset_id(),
            type_name,
            output,
            request
                .asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/baked_lighting_importer.rs"]
mod tests;
