//! Tilemap rendering and collision for Acacia.
//!
//! Shipped so far on this branch:
//! - Asset types: [`Tileset`], [`TileDef`], [`TileCollision`] (+ stored
//!   siblings)
//! - TOML cache loader: [`TilesetLoader`]
//!
//! Pending in later commits on this branch:
//! - `Tilemap` component, `TileData` binary loader, node descriptor
//! - Storage-buffer-backed render pass with visible-range culling
//! - `TilemapPlugin` / `TilemapRenderPlugin` wiring
//!
//! The greedy collision merge that emits `Collider2D::Box` shapes waits on
//! the `acacia-physics2d` runtime. The Tiled `.tmx`/`.tmj` importer is a
//! separate branch.

pub mod loader;
pub mod tileset;

pub use loader::TilesetLoader;
pub use tileset::{
    StoredTileCollision, StoredTileDef, StoredTileset, TileCollision, TileDef, Tileset,
};

use acacia_app::{App, Plugin};

/// Plugin scaffold for the tilemap subsystem. Fully wired in a later commit
/// on this branch; included now so dependents continue to compile.
pub struct TilemapPlugin;

impl Plugin for TilemapPlugin {
    fn build(&self, _app: &mut App) {
        // Intentionally empty — final wiring lands with the render plugin.
    }
}
