use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

pub const COPY_IMPORTER_ALGORITHM: &str = "verbatim-acaciadata";

pub struct CopyImporter;

impl Importer for CopyImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "copy",
            COPY_IMPORTER_ALGORITHM,
            "acacia-core",
            [
                "txt", "json", "toml", "yaml", "cur", "eot", "otf", "svg", "ttf", "woff", "woff2",
            ],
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

        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let type_name = match extension.as_str() {
            "txt" | "json" | "toml" | "yaml" => {
                <acacia_loader::Text as acacia_core::Asset>::TYPE_NAME.to_string()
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
            "copy-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn copied_text_and_binary_files_keep_core_types() {
        let asset_dir = temp();
        let cache_dir = temp();
        for (file_name, expected_type) in [
            ("notes.txt", "acacia.loader.text"),
            ("config.json", "acacia.loader.text"),
            ("CONFIG.JSON", "acacia.loader.text"),
            ("font.woff2", "acacia.loader.bytes"),
        ] {
            let source = asset_dir.join(file_name);
            fs::write(&source, b"payload").expect("write source");
            let ctx = make_ctx(&cache_dir, &source);
            let result = CopyImporter.execute(&ctx).expect("import");
            assert_eq!(result.outputs[0].type_name, expected_type);
        }
    }
}
