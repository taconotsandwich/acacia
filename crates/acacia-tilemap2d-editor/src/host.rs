//! Registers the 2D tilemap dimension handler for `acacia-tilemap-editor`.

use acacia_tilemap_editor::dimension::TilemapDimension;
use acacia_tilemap_editor::host::TilemapDimensionHandler;

use crate::{tile_data, tileset_tiles};

const DIMENSION_HANDLER: TilemapDimensionHandler = TilemapDimensionHandler {
    dimension: TilemapDimension::D2,
    component_key: "acacia.render2d.Tilemap2D",
    tile_data_extension: "tile-data",
    query_tile_data: tile_data::answer,
    tileset_tiles: tileset_tiles::answer,
};

#[cfg(test)]
#[path = "tests/host.rs"]
mod tests;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    registry.add(DIMENSION_HANDLER);
}
