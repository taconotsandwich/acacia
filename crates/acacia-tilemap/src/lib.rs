//! Tilemap rendering and collision for Acacia.
//!
//! Shipped so far on this branch:
//! - Asset types: [`Tileset`], [`TileDef`], [`TileCollision`] (+ stored
//!   siblings)
//! - TOML cache loader: [`TilesetLoader`]
//! - [`Tilemap`] component, [`TileData`] binary asset + [`TileDataLoader`]
//! - Node-file descriptor for `Tilemap`
//! - Pure-logic visible-tile-range culling ([`visible_tile_range`])
//! - CPU frame-prep: [`prepare_tilemap`] → [`CollectedTilemap`] (sort key,
//!   `TilemapInfo` uniform, packed visible-tile storage buffer payload)
//! - Storage-buffer-backed WGSL shader source ([`TILEMAP_SHADER_SRC`])
//!
//! Pending in later commits on this branch:
//! - `TilemapRenderFeature` + GPU pipeline + draw-call emission
//! - `TilemapPlugin` / `TilemapRenderPlugin` wiring + tile-data hydration system
//!
//! The greedy collision merge that emits `Collider2D::Box` shapes waits on
//! the `acacia-physics2d` runtime. The Tiled `.tmx`/`.tmj` importer is a
//! separate branch.

pub mod frame_prep;
pub mod loader;
pub mod sort;
pub mod tile_data;
pub mod tilemap;
pub mod tilemap_serde;
pub mod tileset;
pub mod visible_range;

pub use frame_prep::{prepare_tilemap, CollectedTilemap, TilemapInfo, EMPTY_TILE_GPU};
pub use loader::TilesetLoader;
pub use sort::encode_tilemap_sort_key;
pub use tile_data::{ReservedTileId, TileData, TileDataLoader, EMPTY_TILE};
pub use tilemap::{OutOfBounds, TileDataLenMismatch, Tilemap};
pub use tilemap_serde::register_tilemap_descriptor;
pub use tileset::{
    StoredTileCollision, StoredTileDef, StoredTileset, TileCollision, TileDef, Tileset,
};
pub use visible_range::{visible_tile_range, TileRange};

/// Source for `tilemap.wgsl` — embedded into the binary at compile time so
/// the pipeline can be built without filesystem access (matches the
/// `SPRITE_SHADER_SRC` convention).
pub const TILEMAP_SHADER_SRC: &str = include_str!("shaders/tilemap.wgsl");

use acacia_app::{App, Plugin};

/// Plugin scaffold for the tilemap subsystem. Fully wired in a later commit
/// on this branch; included now so dependents continue to compile.
pub struct TilemapPlugin;

impl Plugin for TilemapPlugin {
    fn build(&self, _app: &mut App) {
        // Intentionally empty — final wiring lands with the render plugin.
    }
}
