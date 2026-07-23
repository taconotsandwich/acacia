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
    hash_file, AssetRegistryError, ImportContext, ImportResult, ImportStage, Importer,
    ImporterMetadata,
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

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);

        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id,
            "UIDocument",
            output_path.to_string_lossy().to_string(),
            output_hash,
            std::mem::take(&mut ctx.dependencies),
        ))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use acacia_asset::ImportContext;
    use acacia_core::AssetId;
    use std::collections::HashMap;

    fn make_ctx(cache_dir: &Path, source: &Path) -> ImportContext {
        ImportContext {
            asset_id: AssetId::new(),
            source_path: source.to_string_lossy().to_string(),
            cache_dir: cache_dir.to_string_lossy().to_string(),
            dependencies: Vec::new(),
            asset_dir: None,
            source_relative_path: None,
            asset_ids_by_path: HashMap::new(),
            fingerprint_inputs: Vec::new(),
            settings: acacia_asset::ImporterSettings::empty(),
            target: Default::default(),
        }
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

        let mut ctx = make_ctx(&cache_dir, &source);
        let result = match UIDocumentImporter.import(&mut ctx) {
            Ok(r) => r,
            Err(err) => panic!("import failed: {err}"),
        };
        let output = &result.outputs[0];

        assert_eq!(output.type_name, "UIDocument");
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
