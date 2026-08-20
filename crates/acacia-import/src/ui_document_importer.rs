//! `.html` importer.
//!
//! Source format: a UTF-8 HTML document consumed at runtime by
//! `acacia_ui::document_loader::UIDocumentLoader`, which parses the markup
//! with `html5ever` and extracts inline `<style>` stylesheets and external
//! `<link rel="stylesheet">` hrefs.
//!
//! Pre-processing the HTML+CSS at import time would force this crate to
//! depend on `acacia-ui` (which already depends on `acacia-loader`), so we
//! keep the importer dumb: copy the source bytes through to the cache and
//! tag the catalog entry with the `UIDocument` `type_name` so the runtime
//! catalog routes the file to the right loader.

use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

pub const UI_DOCUMENT_IMPORTER_V1: &str = "v1";

pub struct UIDocumentImporter;

impl Importer for UIDocumentImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "ui-document",
            UI_DOCUMENT_IMPORTER_V1,
            "acacia-ui",
            ["html"],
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

    fn execute(&self, ctx: &ImportExecuteRequest) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(ctx.source_path());

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            "acacia.uicore.uidocument",
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/ui_document_importer/mod.rs"]
mod tests;
