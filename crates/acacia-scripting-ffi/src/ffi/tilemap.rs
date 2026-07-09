//! FFI exports for the `Tilemap` 2D component.
//!
//! Scripts read and write cells (`acacia_tilemap_get_tile` /
//! `acacia_tilemap_set_tile`), query collision and tile properties off the
//! tilemap's loaded [`Tileset`], and convert between world space and grid
//! cells through the same projection math the renderer and the collider
//! generator use. Tile ids cross the boundary as `i32` with `-1` meaning
//! "empty cell".

mod common;

mod cells;
pub use cells::{
    acacia_tilemap_cell_has_collision, acacia_tilemap_get_projection, acacia_tilemap_get_size,
    acacia_tilemap_get_tile, acacia_tilemap_set_tile, acacia_tilemap_tile_has_collision,
};

mod properties;
pub use properties::{
    acacia_tilemap_tile_property_bool, acacia_tilemap_tile_property_f64,
    acacia_tilemap_tile_property_i64, acacia_tilemap_tile_property_string,
};

mod coordinates;
pub use coordinates::{acacia_tilemap_tile_to_world, acacia_tilemap_world_to_tile};

#[cfg(test)]
mod tests;
