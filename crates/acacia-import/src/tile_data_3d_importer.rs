//! `.tile-data-3d` importer.
//!
//! Source format: the canonical `TileData3D` typed payload that
//! `acacia_tilemap::tilemap3d::TileData3DLoader` reads at runtime. The
//! importer passes the bytes through to the cache and tags the entry with the
//! `TileData3D` `type_name`, so the runtime catalog routes the file to that
//! loader.
//!
//! The payload is decoded before it is copied, so malformed or non-canonical
//! cells fail during import rather than at load.

use std::fs;
use std::path::Path;

use acacia_asset::{
    AssetRegistryError, ImportExecuteRequest, ImportResult, ImportStage, Importer, ImporterMetadata,
};
use acacia_tilemap::tilemap3d::TileData3D;

pub const TILE_DATA_3D_IMPORTER_ALGORITHM: &str = "typed-payload";

pub struct TileData3DImporter;

impl Importer for TileData3DImporter {
    fn metadata(&self) -> ImporterMetadata {
        ImporterMetadata::new(
            "tile-data-3d",
            TILE_DATA_3D_IMPORTER_ALGORITHM,
            "acacia-tilemap3d",
            ["tile-data-3d"],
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
        TileData3D::from_bytes(&source_bytes).map_err(|error| {
            AssetRegistryError::Import(format!(
                "invalid tile-data-3d file '{}': {error}",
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
            <TileData3D as acacia_core::Asset>::TYPE_NAME,
            output_path.to_string_lossy().to_string(),
            ctx.asset_dependencies()
                .iter()
                .map(acacia_asset::ImportAssetDependency::asset_id)
                .collect(),
        ))
    }
}

#[cfg(test)]
#[path = "tests/tile_data_3d_importer/mod.rs"]
mod tests;
