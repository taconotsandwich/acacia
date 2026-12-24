//! What the acacia-tilemap package adds to the World View: its plugins, the
//! tilesets and cell data a capture waits for, tile picking and the 2D
//! surface tilemaps draw on, the grid overlay of the selected tilemaps, and
//! the tile counters of the debug and startup stats.

mod assets;
mod geometry;
mod grid;
mod picking;
mod stages;
mod stats;

pub(crate) fn register(registry: &mut acacia_editor_protocol::EditorRegistry) {
    assets::register(registry);
    grid::register(registry);
    picking::register(registry);
    stages::register(registry);
    stats::register(registry);
}
