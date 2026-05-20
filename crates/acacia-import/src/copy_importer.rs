use std::fs;
use std::path::Path;

use acacia_asset::{hash_file, AssetRegistryError, ImportContext, ImportResult, Importer};

pub struct CopyImporter;

impl Importer for CopyImporter {
    fn extensions(&self) -> &[&str] {
        &[
            "txt",
            "json",
            "toml",
            "yaml",
            "acacia-material",
            "acacia-pbr-material",
            "acacia-stylized-material",
            "acmorph",
            "morph",
        ]
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        // `ctx.cache_path` carries the per-profile subdirectory.
        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;

        let type_name = match source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("")
        {
            "acacia-material" => "Material",
            "acacia-pbr-material" => "PbrMaterial",
            "acacia-stylized-material" => "StylizedMaterial",
            "acmorph" | "morph" => "MorphTargetData",
            "txt" | "json" | "toml" | "yaml" => "TextAsset",
            _ => "BinaryAsset",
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
