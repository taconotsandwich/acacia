//! `.tile-data` importer.
//!
//! Source format: a raw little-endian `u16` array, row-major, that mirrors
//! the on-disk layout `acacia_tilemap::tile_data::TileDataLoader` consumes
//! at runtime. The importer's only job is to pass the bytes through to the
//! cache and tag the entry with the `TileData` `type_name` so the runtime
//! catalog routes the file to the right loader.
//!
//! The byte stream is validated for even length (one `u16` per cell). No
//! per-cell semantic check is performed here — `TileDataLoader` rejects
//! malformed cells at load time and the tilemap hydration step rejects
//! length mismatches against the owning `Tilemap.size`.

use std::fs;
use std::path::Path;

use acacia_asset::{
    hash_file, AssetRegistryError, ImportContext, ImportResult, ImportStage, Importer,
    ImporterMetadata,
};

pub struct TileDataImporter;

impl Importer for TileDataImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata {
            id: "tile-data",
            algorithm_version: "v1",
            package: "acacia-render2d",
            extensions: &["tile-data"],
            stage: ImportStage::Source,
        }
    }

    fn import(&self, ctx: &mut ImportContext) -> Result<ImportResult, AssetRegistryError> {
        let source = Path::new(&ctx.source_path);
        let metadata = fs::metadata(source)?;
        if metadata.len() % 2 != 0 {
            return Err(AssetRegistryError::Import(format!(
                "tile-data file '{}' has odd byte length {} (must be a whole number of u16 cells)",
                source.display(),
                metadata.len()
            )));
        }

        let output_path_str = ctx.cache_path(ctx.asset_id);
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        let output_hash = hash_file(&output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id,
            "TileData",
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
            active_profile: Default::default(),
        }
    }

    fn temp() -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!(
            "tile-data-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn passes_through_aligned_byte_stream() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("grid.tile-data");
        let bytes: Vec<u8> = (0u16..32).flat_map(|n| n.to_le_bytes()).collect();
        fs::write(&source, &bytes).expect("write source");

        let mut ctx = make_ctx(&cache_dir, &source);
        let result = match TileDataImporter.import(&mut ctx) {
            Ok(r) => r,
            Err(err) => panic!("import failed: {err}"),
        };
        let output = &result.outputs[0];

        assert_eq!(output.type_name, "TileData");
        let cached = fs::read(&output.output_path).expect("read cache");
        assert_eq!(cached, bytes);

        let _ = fs::remove_dir_all(&asset_dir);
        let _ = fs::remove_dir_all(&cache_dir);
    }

    #[test]
    fn rejects_odd_byte_length() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("grid.tile-data");
        fs::write(&source, [1u8, 2, 3]).expect("write odd-length source");

        let mut ctx = make_ctx(&cache_dir, &source);
        let err = match TileDataImporter.import(&mut ctx) {
            Ok(_) => panic!("odd-length should fail"),
            Err(err) => err,
        };
        assert!(format!("{err}").contains("odd byte length"));

        let _ = fs::remove_dir_all(&asset_dir);
        let _ = fs::remove_dir_all(&cache_dir);
    }
}
