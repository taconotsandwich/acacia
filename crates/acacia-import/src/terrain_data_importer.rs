use std::fs;
use std::path::Path;

use acacia_asset::{hash_file, AssetRegistryError, ImportContext, ImportResult, Importer};

pub const TERRAIN_DATA_IMPORTER_VERSION: &str = "1";

pub struct TerrainDataImporter;

impl Importer for TerrainDataImporter {
    fn id(&self) -> &'static str {
        "terrain-data"
    }

    fn version(&self) -> &'static str {
        TERRAIN_DATA_IMPORTER_VERSION
    }

    fn extensions(&self) -> &[&str] {
        &["terrain", "terrain-tile"]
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
        let extension = source
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("");
        let type_name = match extension {
            "terrain" => "TerrainData",
            "terrain-tile" => "TerrainTileData",
            _ => {
                return Err(AssetRegistryError::Import(format!(
                    "terrain data importer does not support extension '{extension}'"
                )))
            }
        };

        Ok(ImportResult::single(
            ctx.asset_id,
            type_name.to_string(),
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
            input_files: Vec::new(),
            active_profile: Default::default(),
        }
    }

    fn temp() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "terrain-data-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn terrain_files_are_typed_for_runtime_loaders() {
        let asset_dir = temp();
        let cache_dir = temp();
        for (file_name, expected_type) in [
            ("world.terrain", "TerrainData"),
            ("world-x0-y0.terrain-tile", "TerrainTileData"),
        ] {
            let source = asset_dir.join(file_name);
            fs::write(&source, b"payload").expect("write source");
            let mut ctx = make_ctx(&cache_dir, &source);
            let result = TerrainDataImporter.import(&mut ctx).expect("import");
            assert_eq!(result.outputs[0].type_name, expected_type);
        }
    }
}
