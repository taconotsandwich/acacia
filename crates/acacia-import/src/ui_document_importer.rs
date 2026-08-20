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
mod tests {
    use super::*;
    use acacia_asset::ImportExecuteRequest;
    use acacia_core::AssetId;

    fn make_ctx(cache_dir: &Path, source: &Path) -> ImportExecuteRequest {
        crate::test_support::execute_request(
            AssetId::new(),
            source.to_string_lossy(),
            cache_dir.to_string_lossy(),
            acacia_asset::ImporterSettings::empty(),
        )
    }

    fn temp() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "ui-document-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn passes_through_html_bytes_and_tags_uidocument() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("ui.html");
        let html = b"<html><body><div id=\"root\">hi</div></body></html>";
        fs::write(&source, html).expect("write source");

        let ctx = make_ctx(&cache_dir, &source);
        let result = match UIDocumentImporter.execute(&ctx) {
            Ok(r) => r,
            Err(err) => panic!("import failed: {err}"),
        };
        let output = &result.outputs[0];

        assert_eq!(output.type_name, "acacia.uicore.uidocument");
        let cached = fs::read(&output.output_path).expect("read cache");
        assert_eq!(cached.as_slice(), html);

        let _ = fs::remove_dir_all(&asset_dir);
        let _ = fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn declares_html_extension() {
        let importer = UIDocumentImporter;
        assert_eq!(importer.metadata().extensions, &["html"]);
    }
}
