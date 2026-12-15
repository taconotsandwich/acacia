#![forbid(unsafe_code)]

use acacia_import_core::ImporterRegistry;

mod terrain_data_importer;
pub mod tile_import;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(terrain_data_importer::TerrainTileImporter);
}

pub fn terrain_image_importer() -> impl acacia_rendering_import::TerrainImageImporter {
    terrain_data_importer::TerrainSourceImageImporter
}
