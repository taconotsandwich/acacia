use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

pub const COPY_IMPORTER_ALGORITHM: &str = "verbatim-typed-fonts-and-stylesheets";

pub struct CopyImporter;

impl Importer for CopyImporter {
    fn metadata(&self) -> ImporterMetadata {
        let extensions = vec!["txt", "json", "toml", "yaml", "cur", "eot", "woff", "woff2"];
        // With `acacia-ui`, an SVG is a drawing the vector image importer
        // converts; without it, it is bytes like any other file.
        #[cfg(not(feature = "acacia-ui"))]
        let extensions = {
            let mut extensions = extensions;
            extensions.push("svg");
            extensions
        };
        #[cfg(feature = "acacia-ui")]
        let extensions = {
            let mut extensions = extensions;
            extensions.extend(["ttf", "otf", "css"]);
            extensions
        };
        ImporterMetadata::new(
            "copy",
            COPY_IMPORTER_ALGORITHM,
            "acacia-core",
            extensions,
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
        Ok(acacia_asset::ImportAnalysis::new(
            self.metadata().algorithm_version,
        )?)
    }

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());
        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let type_name = match extension.as_str() {
            "txt" | "json" | "toml" | "yaml" => {
                <acacia_loader::Text as acacia_core::Asset>::TYPE_NAME.to_string()
            }
            #[cfg(feature = "acacia-ui")]
            "css" => {
                fs::read_to_string(source)?;
                <acacia_ui_core::CascadingStyleSheets as acacia_core::Asset>::TYPE_NAME.to_string()
            }
            #[cfg(feature = "acacia-ui")]
            "ttf" | "otf" => {
                acacia_ui_text::Font::from_bytes(&fs::read(source)?)
                    .map_err(|error| AssetRegistryError::Import(error.to_string()))?;
                <acacia_ui_text::Font as acacia_core::Asset>::TYPE_NAME.to_string()
            }
            _ => <acacia_loader::Bytes as acacia_core::Asset>::TYPE_NAME.to_string(),
        };
        Ok(ImportResult::single(
            ctx.asset_id(),
            type_name,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/copy_importer/mod.rs"]
mod tests;
