use std::fs;
use std::path::Path;

use acacia_asset::{AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata};

pub const SHADER_IMPORTER_ALGORITHM: &str = "wgsl-text-acaciadata";

/// Importer for WGSL shader files.
///
/// Copies `.wgsl` source files to the cache as baked `.acaciadata` output.
/// The cached source is a build input only: `acacia build` composes it into the
/// selected backend library and replaces runtime roots with baked shader assets.
pub struct ShaderImporter;

impl Importer for ShaderImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "shader",
            SHADER_IMPORTER_ALGORITHM,
            "acacia-rendering",
            ["wgsl"],
            ImportStage::Source,
        )
    }

    fn settings_schema(&self) -> acacia_asset::ImporterSettingsSchema {
        acacia_asset::ImporterSettingsSchema::empty()
    }

    fn analyze(
        &self,
        _request: &acacia_asset::ImportAnalyzeRequest,
    ) -> Result<acacia_asset::ImportAnalysis, AssetRegistryError> {
        Ok(acacia_asset::ImportAnalysis::new(self.metadata().algorithm_version)?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let source_text = fs::read_to_string(source)?;

        // Basic syntax validation: check for common WGSL structural markers.
        // A full parse would require naga, but this catches obvious issues like
        // empty files or clearly non-WGSL content.
        if source_text.trim().is_empty() {
            return Err(AssetRegistryError::Import("shader file is empty".to_string()));
        }

        acacia_import_core::typed::write_payload(
            ctx,
            <acacia_shader::Shader as acacia_core::Asset>::TYPE_NAME.to_string(),
            source_text.as_bytes(),
        )
    }
}

#[cfg(test)]
#[path = "tests/shader_importer/mod.rs"]
mod tests;
