//! Tilemap rendering and collision for Acacia.
//!
//! Shipped on this branch:
//! - Asset types: [`Tileset2D`], [`TileDef2D`], [`TileCollision2D`],
//!   [`TileAnimationFrame`] (+ stored siblings)
//! - Baked `.acaciadata` loader: [`Tileset2DLoader`]
//! - [`RectInt`], integer cell boxes
//! - [`Tilemap2D`] component with [`RectInt`] cell bounds that grow,
//!   [`TileData2D`] binary asset + [`TileData2DLoader`]
//! - Node-file descriptor for `Tilemap2D`
//! - Pure-logic visible-tile-range culling ([`visible_tile_range`])
//! - Per-tilemap CPU prep: [`prepare_tilemap`] → [`CollectedTilemap`] (sort
//!   key, `TilemapInfo` uniform carrying the visible range)
//! - World-level prep system + resource: [`prepare_tilemap_frame_system`]
//!   writes a sorted [`TilemapPreparedFrame`] each frame
//! - Storage-buffer-backed WGSL shader source ([`TILEMAP_SHADER_SRC`]),
//!   declared in the [`TILEMAP_SHADER_VARIANTS`] registry and guarded by
//!   a registry-driven parse/validate test
//! - [`TilemapPlugin2D`] (data registration + tile-data hydration +
//!   physics collider generation)
//! - [`TilemapRenderPlugin2D`] contributes tile draws to the render2d-owned
//!   painter pass and registers frame preparation
//! - GPU pipeline: [`TilemapRenderResources`] cache, bind group layouts,
//!   per-draw info-uniform upload, a resident cell grid per tilemap written
//!   in full or by dirty row, `draw` emission
//! - Greedy collision merge: [`generate_tilemap_2d_colliders_system`] turns
//!   `TileCollision2D::Full` runs into merged `ColliderShape2D::Box` children and
//!   per-tile `TileCollision2D::Shape` into `ColliderShape2D::Polygon` children.
//!   Opt-in via a `Rigidbody2D` on the tilemap entity.
//! - End-to-end coverage:
//!   * `tests/integration/end_to_end.rs` drives plugin install → hydration
//!     → prep on the CPU side without a GPU adapter.
//!   * `tests/pixel_snapshot.rs` exercises the full GPU path against a
//!     headless `GpuDevice`: a 4×4 red atlas + 4×4 tile id 0 grid →
//!     red centre pixel, dark corner. Skips when no adapter is present.
//!   * `tests/integration/collision_integration.rs` drives the full plugin
//!     schedule against a hydrated tilemap with a `Rigidbody2D` and asserts
//!     the generated collider children cover every solid cell and miss every
//!     empty cell, plus a runtime-edit triggering regeneration.

#![forbid(unsafe_code)]

#[cfg(feature = "render")]
pub mod atlas_upload;
#[cfg(feature = "tilemap2d")]
mod auto_tile;
#[cfg(feature = "render")]
mod camera_viewport;
#[cfg(feature = "physics-2d")]
pub mod collision;
#[cfg(feature = "render")]
pub mod frame_prep;
#[cfg(feature = "render")]
pub mod gpu_frame;
#[cfg(feature = "tilemap2d")]
pub mod hydration;
#[cfg(feature = "tilemap2d")]
pub mod loader;
#[cfg(feature = "navigation-2d")]
pub mod navigation;
#[cfg(feature = "lighting-2d")]
pub mod occluder;
#[cfg(feature = "render")]
pub mod pipeline;
#[cfg(feature = "tilemap2d")]
pub mod plugin;
#[cfg(feature = "render")]
pub mod render_contributor;
#[cfg(feature = "render")]
pub mod render_plugin;
#[cfg(feature = "render")]
pub mod render_resources;
#[cfg(feature = "render")]
pub mod sort;
pub mod tile_data;
#[cfg(any(feature = "physics-2d", feature = "navigation-2d", feature = "lighting-2d"))]
mod tile_geometry;
#[cfg(feature = "tilemap2d")]
pub mod scene_tiles;
#[cfg(feature = "tilemap2d")]
mod tile_merge;
#[cfg(feature = "tilemap2d")]
pub mod tilemap;
#[cfg(feature = "tilemap2d")]
pub mod tilemap_animation;
#[cfg(feature = "tilemap2d")]
pub mod tilemap_animation_loader;
#[cfg(feature = "tilemap2d")]
pub mod tilemap_animation_serde;
#[cfg(feature = "tilemap2d")]
pub mod tilemap_serde;
#[cfg(feature = "tilemap2d")]
pub mod tileset;
#[cfg(feature = "tilemap2d")]
pub mod visible_range;

#[cfg(feature = "physics-2d")]
pub use collision::{TilemapColliderChild, TilemapColliderState, generate_tilemap_2d_colliders_system};
#[cfg(feature = "render")]
pub use frame_prep::{
    CollectedTilemap, TilemapDrawSlice, TilemapInfo, TilemapPreparedFrame, TilemapSortMode, TilemapUploadKeys,
    prepare_tilemap, prepare_tilemap_frame_system,
};
#[cfg(feature = "render")]
pub use gpu_frame::{TilemapGpuPreparedFrame, upload_tilemap_gpu_frame_system};
#[cfg(feature = "tilemap2d")]
pub use hydration::hydrate_tilemap_2d_tiles_system;
#[cfg(feature = "tilemap2d")]
pub use loader::Tileset2DLoader;
#[cfg(feature = "navigation-2d")]
pub use navigation::tilemap_navigation_sources_system;
#[cfg(feature = "lighting-2d")]
pub use occluder::{TilemapOccluderChild, TilemapOccluderState, generate_tilemap_2d_occluders_system};
#[cfg(feature = "render")]
pub use pipeline::{
    TilemapPipelineDescriptor, compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
};
#[cfg(feature = "tilemap2d")]
pub use plugin::{SYNC_TILEMAP2D_SCENE_TILES_SET, TilemapPlugin2D};
#[cfg(feature = "render")]
pub use render_contributor::{TILEMAP_DRAW_CONTRIBUTOR, TILEMAP_DRAW_CONTRIBUTOR_ID};
#[cfg(feature = "render")]
pub use render_plugin::TilemapRenderPlugin2D;
#[cfg(feature = "render")]
pub use render_resources::{TilemapRenderResources, prepare_tilemap_render_resources_system};
#[cfg(feature = "render")]
pub use sort::{encode_tilemap_sort_key, encode_tilemap_sort_key_with_depth};
#[cfg(feature = "tilemap2d")]
pub use scene_tiles::{TilemapSceneTileChild2D, TilemapSceneTileState2D, sync_tilemap_2d_scene_tiles_system};
pub use tile_data::{
    TileCell2D, TileData2D, TileData2DDecodeError, TileData2DLoader, TileDataLenMismatch, TilemapBoundsError2D,
};
#[cfg(any(feature = "physics-2d", feature = "lighting-2d"))]
pub use tilemap::{TILEMAP_COLLISION_CHUNK_SIZE, TilemapCollisionChunk};
#[cfg(feature = "tilemap2d")]
pub use tilemap::{Tilemap2D, TilemapProjection, TilemapTintError};
#[cfg(feature = "tilemap2d")]
pub use tilemap_animation::{
    TilemapAnimationClip, TilemapAnimationClipError, TilemapAnimationFrame, TilemapAnimator,
    tilemap_animator_tick_system,
};
#[cfg(feature = "tilemap2d")]
pub use tilemap_animation_loader::{
    StoredTilemapAnimationClip, StoredTilemapAnimationFrame, TilemapAnimationClipLoader,
};
#[cfg(feature = "tilemap2d")]
pub use tilemap_animation_serde::register_tilemap_animator_descriptor;
#[cfg(feature = "tilemap2d")]
pub use tilemap_serde::register_tilemap_2d_descriptor;
#[cfg(feature = "tilemap2d")]
pub use tileset::{
    StoredTileCollision2D, StoredTileDef2D, StoredTileNavigation2D, StoredTileOccluder2D, StoredTileset2D,
    TileAnimationFrame, TileCollision2D, TileDef2D, TileNavigation2D, TileNavigationShape2D, TileOccluder2D, Tileset2D,
};
#[cfg(feature = "tilemap2d")]
pub use visible_range::{TileRange, visible_tile_range};

/// Source for `tilemap.wgsl` — embedded into the binary at compile time so
/// the pipeline can be built without filesystem access (matches the
/// `SPRITE_SHADER_SRC` convention).
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_SHADER_SRC: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/tilemap.wgsl"));

/// Every WGSL module this crate feeds to wgpu, as statically enumerable
/// shader variant sets: the single static tilemap shader, with no includes.
/// Its variants for display colours encode them for a non-sRGB target; its
/// variants for a lit 2D pass register as a set of their own, which only a
/// player with 2D lighting selects.
///
/// `tests/integration/shader_parse.rs` validates the registry through
/// `acacia_shader::validate_variant_set`; AOT staging enumerates it to
/// learn the crate's full shader surface without scanning source.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[TILEMAP_VARIANT, TILEMAP_LIT_VARIANT];

/// The tilemap shader's variants for a target of display colours.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_DISPLAY_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[TILEMAP_VARIANT];

/// The tilemap shader's variants for a lit 2D pass, which also writes the
/// normals 2D lighting reads.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_LIT_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[TILEMAP_LIT_VARIANT];

#[cfg(feature = "shader-authoring")]
const TILEMAP_INCLUDES: &[(&str, &str)] = &[
    (
        "shaders/common/view_uniform.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/view_uniform.wgsl")),
    ),
    (
        "shaders/common/color.wgsl",
        include_str!(concat!(env!("OUT_DIR"), "/shaders/common/color.wgsl")),
    ),
];

#[cfg(feature = "shader-authoring")]
const TILEMAP_VARIANT: acacia_shader::ShaderVariantSet = acacia_shader::ShaderVariantSet {
    name: pipeline::TILEMAP_SHADER,
    root_path: "tilemap.wgsl",
    root_source: TILEMAP_SHADER_SRC,
    includes: TILEMAP_INCLUDES,
    define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
};

#[cfg(feature = "shader-authoring")]
const TILEMAP_LIT_VARIANT: acacia_shader::ShaderVariantSet = acacia_shader::ShaderVariantSet {
    name: pipeline::TILEMAP_LIT_SHADER,
    root_path: "tilemap.wgsl",
    root_source: TILEMAP_SHADER_SRC,
    includes: TILEMAP_INCLUDES,
    define_sets: &[&["LIT_TARGET"]],
};

pub mod engine;
pub mod script;

#[cfg(test)]
#[global_allocator]
static TEST_ALLOCATOR: acacia_benchmark_support::ThreadCountingAllocator =
    acacia_benchmark_support::ThreadCountingAllocator;
