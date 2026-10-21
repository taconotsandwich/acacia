//! Tilemap rendering and collision for Acacia.
//!
//! Shipped on this branch:
//! - Asset types: [`Tileset`], [`TileDef`], [`TileCollision`],
//!   [`TileAnimationFrame`] (+ stored siblings)
//! - Baked `.acaciadata` loader: [`TilesetLoader`]
//! - [`Tilemap2D`] component, [`TileData`] binary asset + [`TileDataLoader`]
//! - Node-file descriptor for `Tilemap2D`
//! - Pure-logic visible-tile-range culling ([`visible_tile_range`])
//! - Per-tilemap CPU prep: [`prepare_tilemap`] → [`CollectedTilemap`] (sort
//!   key, `TilemapInfo` uniform, packed visible-tile storage buffer payload)
//! - World-level prep system + resource: [`prepare_tilemap_frame_system`]
//!   writes a sorted [`TilemapPreparedFrame`] each frame
//! - Storage-buffer-backed WGSL shader source ([`TILEMAP_SHADER_SRC`]),
//!   declared in the [`TILEMAP_SHADER_VARIANTS`] registry and guarded by
//!   a registry-driven parse/validate test
//! - [`TilemapPlugin`] (data registration + tile-data hydration +
//!   physics collider generation)
//! - [`TilemapRenderPlugin`] contributes tile draws to the render2d-owned
//!   painter pass and registers frame preparation
//! - GPU pipeline: [`TilemapRenderResources`] cache, bind group layouts,
//!   per-draw info-uniform + tile-storage-buffer upload, `draw` emission
//! - Greedy collision merge: [`generate_tilemap_colliders_system`] turns
//!   `TileCollision::Full` runs into merged `Collider2D::Box` children and
//!   per-tile `TileCollision::Shape` into `Collider2D::Polygon` children.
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

#[cfg(feature = "render")]
pub mod atlas_upload;
#[cfg(feature = "render")]
mod camera_viewport;
#[cfg(feature = "physics-2d")]
pub mod collision;
#[cfg(feature = "ffi")]
pub mod ffi;
#[cfg(feature = "render")]
pub mod frame_prep;
#[cfg(feature = "render")]
pub mod gpu_frame;
pub mod hydration;
pub mod loader;
#[cfg(feature = "render")]
pub mod pipeline;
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
pub mod tilemap;
pub mod tilemap_animation;
pub mod tilemap_animation_loader;
pub mod tilemap_animation_serde;
pub mod tilemap_serde;
pub mod tileset;
pub mod visible_range;

#[cfg(feature = "physics-2d")]
pub use collision::{
    generate_tilemap_colliders_system, TilemapColliderChild, TilemapColliderState,
};
#[cfg(feature = "render")]
pub use frame_prep::{
    prepare_tilemap, prepare_tilemap_frame_system, CollectedTilemap, TilemapInfo,
    TilemapPreparedFrame, TilemapUploadKeys,
};
#[cfg(feature = "render")]
pub use gpu_frame::{upload_tilemap_gpu_frame_system, TilemapGpuPreparedFrame};
pub use hydration::hydrate_tilemap_tiles_system;
pub use loader::TilesetLoader;
#[cfg(feature = "render")]
pub use pipeline::{
    compile_tilemap_shader, create_tilemap_pipeline, info_tiles_bind_group_layout,
    TilemapPipelineDescriptor,
};
pub use plugin::TilemapPlugin;
#[cfg(feature = "render")]
pub use render_contributor::{TILEMAP_DRAW_CONTRIBUTOR, TILEMAP_DRAW_CONTRIBUTOR_ID};
#[cfg(feature = "render")]
pub use render_plugin::TilemapRenderPlugin;
#[cfg(feature = "render")]
pub use render_resources::{prepare_tilemap_render_resources_system, TilemapRenderResources};
#[cfg(feature = "render")]
pub use sort::encode_tilemap_sort_key;
pub use tile_data::{TileCell, TileData, TileDataDecodeError, TileDataLoader};
pub use tilemap::{
    iso_grid_to_local, iso_local_to_grid, OutOfBounds, Projection, TileDataLenMismatch, Tilemap2D,
};
#[cfg(feature = "physics-2d")]
pub use tilemap::{TilemapCollisionChunk, TILEMAP_COLLISION_CHUNK_SIZE};
pub use tilemap_animation::{
    tilemap_animator_tick_system, AnimationClip, AnimationClipError, TilemapAnimationFrame,
    TilemapAnimator,
};
pub use tilemap_animation_loader::{
    AnimationClipLoader, StoredAnimationClip, StoredTilemapAnimationFrame,
};
pub use tilemap_animation_serde::register_tilemap_animator_descriptor;
pub use tilemap_serde::register_tilemap_descriptor;
pub use tileset::{
    canonical_tileset_handle, StoredTileCollision, StoredTileDef, StoredTileset,
    TileAnimationFrame, TileCollision, TileDef, Tileset,
};
pub use visible_range::{visible_tile_range, TileRange};

/// Source for `tilemap.wgsl` — embedded into the binary at compile time so
/// the pipeline can be built without filesystem access (matches the
/// `SPRITE_SHADER_SRC` convention).
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_SHADER_SRC: &str =
    include_str!(concat!(env!("OUT_DIR"), "/shaders/tilemap.wgsl"));

/// Every WGSL module this crate feeds to wgpu, as statically enumerable
/// shader variant sets: the single static tilemap shader, with no includes.
/// Its variants for display colours encode them for a non-sRGB target; its
/// variants for a scene-referred target, the `hdr` a tone map resolves,
/// register as a set of their own, which only a player with either 3D
/// rendering or post effects selects, and so do its variants for a lit 2D
/// pass, which only a player with 2D lighting selects.
///
/// `tests/integration/shader_parse.rs` validates the registry through
/// `acacia_shader::validate_variant_set`; AOT staging enumerates it to
/// learn the crate's full shader surface without scanning source.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[
    TILEMAP_VARIANT,
    TILEMAP_SCENE_REFERRED_VARIANT,
    TILEMAP_LIT_VARIANT,
];

/// The tilemap shader's variants for a target of display colours.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_DISPLAY_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[TILEMAP_VARIANT];

/// The tilemap shader's variants for a scene-referred target.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_SCENE_REFERRED_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] =
    &[TILEMAP_SCENE_REFERRED_VARIANT];

/// The tilemap shader's variants for a lit 2D pass, which also writes the
/// normals 2D lighting reads.
#[cfg(feature = "shader-authoring")]
pub const TILEMAP_LIT_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[TILEMAP_LIT_VARIANT];

#[cfg(feature = "shader-authoring")]
const TILEMAP_VARIANT: acacia_shader::ShaderVariantSet = acacia_shader::ShaderVariantSet {
    name: pipeline::TILEMAP_SHADER,
    root_path: "tilemap.wgsl",
    root_source: TILEMAP_SHADER_SRC,
    includes: &[],
    define_sets: &[&[], &["TARGET_NEEDS_SRGB_ENCODE"]],
};

#[cfg(feature = "shader-authoring")]
const TILEMAP_SCENE_REFERRED_VARIANT: acacia_shader::ShaderVariantSet =
    acacia_shader::ShaderVariantSet {
        name: pipeline::TILEMAP_SCENE_REFERRED_SHADER,
        root_path: "tilemap.wgsl",
        root_source: TILEMAP_SHADER_SRC,
        includes: &[],
        define_sets: &[&["SCENE_REFERRED_TARGET"]],
    };

#[cfg(feature = "shader-authoring")]
const TILEMAP_LIT_VARIANT: acacia_shader::ShaderVariantSet = acacia_shader::ShaderVariantSet {
    name: pipeline::TILEMAP_LIT_SHADER,
    root_path: "tilemap.wgsl",
    root_source: TILEMAP_SHADER_SRC,
    includes: &[],
    define_sets: &[&["LIT_TARGET"]],
};
