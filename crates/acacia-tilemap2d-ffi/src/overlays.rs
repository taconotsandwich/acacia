use std::collections::HashMap;

use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_read_value, overlay_update_value};
use acacia_tilemap::TileCell2D;

type TilemapTileWrites = HashMap<(i32, i32), TileCell2D>;

/// Record a script's pending write of `tile`, flips included, at cell
/// `(x, y)`; a clear is the empty cell.
pub fn overlay_record_tilemap_tile(entity: Entity, x: i32, y: i32, tile: TileCell2D) {
    overlay_update_value::<TilemapTileWrites>(entity, "acacia.tilemap.tiles", |tiles| {
        tiles.insert((x, y), tile);
    });
}

/// The script's pending write at cell `(x, y)`, or `None` when it wrote none.
pub fn overlay_get_tilemap_tile(entity: Entity, x: i32, y: i32) -> Option<TileCell2D> {
    overlay_read_value(entity, "acacia.tilemap.tiles", |tiles: &TilemapTileWrites| {
        tiles.get(&(x, y)).copied()
    })
    .flatten()
}
