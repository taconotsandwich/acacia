#![forbid(unsafe_code)]

mod scene_tiles;
mod tile_data_importer;
pub mod tiled_map;
mod tiled_map_importer;
mod tiled_object;
pub mod tiled_tileset;
mod tiled_tileset_emit;
mod tileset_importer;
pub mod tileset_settings;
pub mod tileset_slicing;

use acacia_import_core::ImporterRegistry;

pub use tile_data_importer::TileDataImporter;
pub use tiled_map_importer::TiledMapImporter;
pub use tileset_importer::TilesetImporter;

pub fn register(registry: &mut impl ImporterRegistry) {
    registry.register_builtin(TilesetImporter);
    registry.register_builtin(TiledMapImporter);
    registry.register_builtin(TileDataImporter);
}

#[cfg(test)]
#[path = "tests/register/mod.rs"]
mod tests;
