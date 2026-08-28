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

pub const TILE_DATA_IMPORTER_ALGORITHM: &str = "typed-payload";

pub struct TileDataImporter;

impl Importer for TileDataImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "tile-data",
            TILE_DATA_IMPORTER_ALGORITHM,
            "acacia-rendering2d",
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

    fn execute(
        &self,
        ctx: &ImportExecuteRequest,
        _progress: &mut dyn acacia_asset::ImportProgressSink,
    ) -> Result<ImportResult, AssetRegistryError> {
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
            <acacia_tilemap::TileData as acacia_core::Asset>::TYPE_NAME,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/tile_data_importer/mod.rs"]
mod tests;
