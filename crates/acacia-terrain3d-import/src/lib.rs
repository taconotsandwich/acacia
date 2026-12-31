#![forbid(unsafe_code)]

use std::sync::Arc;

use acacia_import_core::ImporterRegistry;

mod terrain_asset_importer;
mod terrain_data_importer;
pub mod tile_import;

pub use terrain_asset_importer::TerrainDataImporter;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(terrain_data_importer::TerrainTileImporter);
    registry.register_typed_data(Arc::new(terrain_asset_importer::TerrainDataImporter));
}

pub fn terrain_image_importer() -> impl acacia_rendering_import::TerrainImageImporter {
    terrain_data_importer::TerrainSourceImageImporter
}
