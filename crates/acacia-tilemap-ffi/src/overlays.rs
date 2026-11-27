use std::collections::HashMap;

use acacia_core::Entity;
use acacia_scripting_core::script_commands::{overlay_read_value, overlay_update_value};

type TilemapTileWrites = HashMap<(i32, i32), Option<u32>>;

pub fn overlay_record_tilemap_tile(entity: Entity, x: i32, y: i32, tile: Option<u32>) {
    overlay_update_value::<TilemapTileWrites>(entity, "acacia.tilemap.tiles", |tiles| {
        tiles.insert((x, y), tile);
    });
}

pub fn overlay_get_tilemap_tile(entity: Entity, x: i32, y: i32) -> Option<Option<u32>> {
    overlay_read_value(
        entity,
        "acacia.tilemap.tiles",
        |tiles: &TilemapTileWrites| tiles.get(&(x, y)).copied(),
    )
    .flatten()
}
