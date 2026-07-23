use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_file, AssetRegistryError, ImportContext, ImportResult, ImportStage, Importer,
    ImporterMetadata,
};

pub struct CopyImporter;

impl Importer for CopyImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "copy",
            "v1",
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

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        // `ctx.cache_path` carries the exact-target subdirectory.
        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;

        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let type_name = match extension.as_str() {
            "txt" | "json" | "toml" | "yaml" => "TextAsset".to_string(),
            _ => "BinaryAsset".to_string(),
        };
        Ok(ImportResult::single(
            ctx.asset_id,
            type_name,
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
            ("notes.txt", "TextAsset"),
            ("config.json", "TextAsset"),
            ("CONFIG.JSON", "TextAsset"),
            ("font.woff2", "BinaryAsset"),
        ] {
            let source = asset_dir.join(file_name);
            fs::write(&source, b"payload").expect("write source");
            let mut ctx = make_ctx(&cache_dir, &source);
            let result = CopyImporter.import(&mut ctx).expect("import");
            assert_eq!(result.outputs[0].type_name, expected_type);
        }
    }
}
