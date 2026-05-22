use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_file, read_acaciadata_type_header, AssetRegistryError, ImportContext, ImportResult,
    Importer,
};

pub struct CopyImporter;

impl Importer for CopyImporter {
    fn id(&self) -> &'static str {
        "copy"
    }

    fn extensions(&self) -> &[&str] {
        &[
            "txt",
            "json",
            "toml",
            "yaml",
            // Packaged web/native UI support files. They are copied verbatim
            // and typed as BinaryAsset until a runtime loader claims them.
            "cur",
            "eot",
            "otf",
            "svg",
            "ttf",
            "woff",
            "woff2",
            // Material assets and project settings all use the
            // `.acaciadata` TOML envelope with a `type = "..."` header.
            // See acacia_asset::acaciadata for the format.
            "acaciadata",
            // .acmorph is bincode-binary, kept separate from .acaciadata.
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

        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        let type_name = match extension {
            "acmorph" | "morph" => "MorphTargetData".to_string(),
            "acaciadata" => {
                // Material/data-asset type is encoded in the file's
                // `type = "..."` header. Material loaders register
                // `"acacia.material.unlit"`, `"acacia.material.pbr"`, and
                // `"acacia.material.stylized"` as type-name aliases (see
                // `acacia_loader::server::catalog_type_aliases`), so the
                // header value can be stored verbatim in the registry.
                read_acaciadata_type_header(source).unwrap_or_else(|| "TextAsset".to_string())
            }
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

// `.acaciadata` header parsing now lives in `acacia_asset::acaciadata`
// so importers (this file) and runtime loaders (acacia-material, etc.)
// agree on the envelope shape from one place. See its `tests` module for
// the round-trip coverage the local copy used to provide.
