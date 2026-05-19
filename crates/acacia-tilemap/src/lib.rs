//! Tilemap rendering and collision for Acacia.
//!
//! Foundation scaffold. The `Tilemap` component, `Tileset` asset,
//! storage-buffer-backed render pass, greedy collision merge, and Tiled
//! `.tmx`/`.tmj` importer land in the `2d/tilemap` and `2d/tiled-import`
//! branches.

use acacia_app::{App, Plugin};

/// Plugin scaffold for the tilemap subsystem.
pub struct TilemapPlugin;

impl Plugin for TilemapPlugin {
    fn build(&self, _app: &mut App) {
        // Intentionally empty in the foundation branch.
    }
}
