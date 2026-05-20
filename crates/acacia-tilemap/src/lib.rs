//! Tilemap rendering and collision for Acacia.
//!
//! Shipped so far on this branch:
//! - Asset types: [`Tileset`], [`TileDef`], [`TileCollision`] (+ stored
//!   siblings)
//! - TOML cache loader: [`TilesetLoader`]
//! - [`Tilemap`] component, [`TileData`] binary asset + [`TileDataLoader`]
//! - Node-file descriptor for `Tilemap`
//!
//! Pending in later commits on this branch:
//! - Storage-buffer-backed render pass with visible-range culling
//! - `TilemapPlugin` / `TilemapRenderPlugin` wiring + tile-data hydration system
//!
//! The greedy collision merge that emits `Collider2D::Box` shapes waits on
//! the `acacia-physics2d` runtime. The Tiled `.tmx`/`.tmj` importer is a
//! separate branch.

pub mod loader;
pub mod tile_data;
pub mod tilemap;
pub mod tilemap_serde;
pub mod tileset;

pub use loader::TilesetLoader;
pub use tile_data::{ReservedTileId, TileData, TileDataLoader, EMPTY_TILE};
pub use tilemap::{OutOfBounds, TileDataLenMismatch, Tilemap};
pub use tilemap_serde::register_tilemap_descriptor;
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
