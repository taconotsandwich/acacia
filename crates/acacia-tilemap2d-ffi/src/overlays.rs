use std::collections::HashMap;

use acacia_core::{Color, Entity};
use acacia_scripting_core::script_commands::{
    overlay_get_value, overlay_read_value, overlay_record_value, overlay_update_value,
};
use acacia_tilemap::{TileCell2D, Tilemap2D, TilemapProjection};
use acacia_tilemap_core::{TilemapStaggerAxis, TilemapStaggerIndex};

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

/// Record a script's pending write of the layer color.
pub fn overlay_record_tilemap_color(entity: Entity, color: Color) {
    overlay_record_value(entity, "acacia.tilemap.color", color);
}

/// The script's pending layer color, or `None` when it wrote none.
pub fn overlay_get_tilemap_color(entity: Entity) -> Option<Color> {
    overlay_get_value(entity, "acacia.tilemap.color")
}

/// Record a script's pending write of the tint palette.
pub fn overlay_record_tilemap_tint_palette(entity: Entity, palette: Vec<Color>) {
    overlay_record_value(entity, "acacia.tilemap.tint_palette", palette);
}

/// `read` of the script's pending tint palette, or `None` when it wrote none.
pub fn overlay_read_tilemap_tint_palette<R>(entity: Entity, read: impl FnOnce(&[Color]) -> R) -> Option<R> {
    overlay_read_value(entity, "acacia.tilemap.tint_palette", |palette: &Vec<Color>| {
        read(palette)
    })
}

/// A `Tilemap2D`'s cell layout settings, as the calling script sees them.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TilemapLayout {
    pub projection: TilemapProjection,
    pub stagger_axis: TilemapStaggerAxis,
    pub stagger_index: TilemapStaggerIndex,
    pub hex_side_length: u32,
}

impl TilemapLayout {
    /// The settings `tilemap` holds.
    pub fn of(tilemap: &Tilemap2D) -> Self {
        Self {
            projection: tilemap.projection(),
            stagger_axis: tilemap.stagger_axis(),
            stagger_index: tilemap.stagger_index(),
            hex_side_length: tilemap.hex_side_length(),
        }
    }
}

/// Record a script's pending write of the layout settings, the settings it
/// left alone included.
pub fn overlay_record_tilemap_layout(entity: Entity, layout: TilemapLayout) {
    overlay_record_value(entity, "acacia.tilemap.layout", layout);
}

/// The script's pending layout settings, or `None` when it wrote none.
pub fn overlay_get_tilemap_layout(entity: Entity) -> Option<TilemapLayout> {
    overlay_get_value(entity, "acacia.tilemap.layout")
}

/// Record a script's pending write of the deterministic auto-tile seed.
pub fn overlay_record_tilemap_auto_tile_seed(entity: Entity, seed: u64) {
    overlay_record_value(entity, "acacia.tilemap.auto_tile_seed", seed);
}

/// The script's pending auto-tile seed, or `None` when it wrote none.
pub fn overlay_get_tilemap_auto_tile_seed(entity: Entity) -> Option<u64> {
    overlay_get_value(entity, "acacia.tilemap.auto_tile_seed")
}
