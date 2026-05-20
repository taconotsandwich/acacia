//! Tilemap rendering and collision for Acacia.
//!
//! Shipped on this branch:
//! - Asset types: [`Tileset`], [`TileDef`], [`TileCollision`] (+ stored
//!   siblings)
//! - TOML cache loader: [`TilesetLoader`]
//! - [`Tilemap`] component, [`TileData`] binary asset + [`TileDataLoader`]
//! - Node-file descriptor for `Tilemap`
//! - Pure-logic visible-tile-range culling ([`visible_tile_range`])
//! - Per-tilemap CPU prep: [`prepare_tilemap`] → [`CollectedTilemap`] (sort
//!   key, `TilemapInfo` uniform, packed visible-tile storage buffer payload)
//! - World-level prep system + resource: [`prepare_tilemap_frame_system`]
//!   writes a sorted [`TilemapPreparedFrame`] each frame, ready for the
//!   render feature to consume
//! - Storage-buffer-backed WGSL shader source ([`TILEMAP_SHADER_SRC`])
//! - [`TilemapPlugin`] (data registration + tile-data hydration)
//! - [`TilemapRenderPlugin`] + [`TilemapRenderFeature`] (render-graph
//!   wiring + frame-prep system registration)
//!
//! The full data path is exercised end-to-end via `App::run_once` in
//! `tests/end_to_end.rs`: plugin install → component spawn → hydration →
//! frame prep → sorted `TilemapPreparedFrame`.
//!
//! Still pending on a follow-on branch (matching the sprite team's two-
//! branch split):
//! - GPU draw emission — wgpu pipeline cache, view/info/atlas bind groups,
//!   storage-buffer upload, `draw` call. The `tilemap_forward` pass is
//!   registered in the render graph and the prepared frame is built every
//!   frame; only the pass execute body is currently a no-op.
//! - Pixel-snapshot regression test (depends on the GPU pipeline).
//! - Greedy collision merge — waits on `acacia-physics2d`'s `Collider2D`.
//! - Tiled `.tmx`/`.tmj` importer — its own branch.

pub mod frame_prep;
pub mod hydration;
pub mod loader;
pub mod pipeline;
pub mod plugin;
pub mod render_feature;
pub mod render_plugin;
pub mod render_resources;
pub mod sort;
pub mod tile_data;
pub mod tilemap;
pub mod tilemap_serde;
pub mod tileset;
pub mod visible_range;

pub use frame_prep::{
    prepare_tilemap, prepare_tilemap_frame_system, CollectedTilemap, TilemapInfo,
    TilemapPreparedFrame, EMPTY_TILE_GPU,
};
pub use hydration::hydrate_tilemap_tiles_system;
pub use loader::TilesetLoader;
pub use pipeline::{
    compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
    TilemapPipelineDescriptor,
};
pub use plugin::TilemapPlugin;
pub use render_feature::{TilemapRenderFeature, TILEMAP_FEATURE_ID};
pub use render_plugin::TilemapRenderPlugin;
pub use render_resources::{prepare_tilemap_render_resources_system, TilemapRenderResources};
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
