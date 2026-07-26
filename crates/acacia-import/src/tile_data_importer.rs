//! `.tile-data` importer.
//!
//! Source format: the canonical `TileData` binary payload that mirrors
//! the on-disk layout `acacia_tilemap::tile_data::TileDataLoader` consumes
//! at runtime. The importer's only job is to pass the bytes through to the
//! cache and tag the entry with the `TileData` `type_name` so the runtime
//! catalog routes the file to the right loader.
//!
//! The byte stream is decoded before copying so malformed cells fail during
//! import. The tilemap hydration step validates grid length against the owning
//! `Tilemap.size`.

use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};

pub struct TileDataImporter;

impl Importer for TileDataImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "tile-data",
            "canonical-tile-cell",
            "acacia-render2d",
            ["tile-data"],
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
        let source_bytes = fs::read(source)?;
        acacia_tilemap::TileData::from_bytes(&source_bytes).map_err(|error| {
            AssetRegistryError::Import(format!(
                "invalid tile-data file '{}': {error}",
                source.display()
            ))
        })?;

        let output_path_str = ctx.output_path(ctx.asset_id());
        let output_path = Path::new(&output_path_str).to_path_buf();
        if let Some(parent) = output_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::copy(source, &output_path)?;

        Ok(ImportResult::single(
            ctx.asset_id(),
            "TileData",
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
            "tile-data-importer-test-{}",
            uuid::Uuid::new_v4().simple()
        ));
        std::fs::create_dir_all(&p).expect("mkdir tempdir");
        p
    }

    #[test]
    fn passes_through_canonical_tile_data() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("grid.tile-data");
        let bytes = acacia_tilemap::TileData::from_tiles(vec![
            acacia_tilemap::TileCell::new(0),
            acacia_tilemap::TileCell::EMPTY,
            acacia_tilemap::TileCell::transformed(7, true, false, true),
        ])
        .to_bytes();
        fs::write(&source, &bytes).expect("write source");

        let ctx = make_ctx(&cache_dir, &source);
        let result = match TileDataImporter.execute(&ctx) {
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
    fn rejects_two_byte_tile_data() {
        let asset_dir = temp();
        let cache_dir = temp();
        let source = asset_dir.join("grid.tile-data");
        fs::write(&source, [1u8, 0]).expect("write two-byte payload");

        let ctx = make_ctx(&cache_dir, &source);
        let err = match TileDataImporter.execute(&ctx) {
            Ok(_) => panic!("two-byte payload should fail"),
            Err(err) => err,
        };
        assert!(format!("{err}").contains("ACTLDATA magic"));

        let _ = fs::remove_dir_all(&asset_dir);
        let _ = fs::remove_dir_all(&cache_dir);
    }
}
