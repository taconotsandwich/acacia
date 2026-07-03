//! Terrain authoring runtime for Acacia.
//!
//! This crate implements heightmap-based terrain per spec the design notes.
//! The system is built in slices. Landed so far:
//!
//! - [`HoleMask`]: packed bit-array of per-vertex hole flags
//! - [`TerrainLayer`]: material layer description used by the splatmap blend
//! - [`TerrainData`], [`TerrainTileData`], [`HeightmapFormat`]: pure data
//!   model for terrain assets and per-tile binary payloads
//! - [`Terrain`]: root ECS component referencing a [`TerrainData`] asset
//! - [`StreamingConfig`], [`TileState`]: streaming inputs and the per-tile
//!   lifecycle enum (state machine wiring lands with the streaming slice)
//! - [`TerrainDataLoader`]: TOML loader producing [`TerrainData`] from
//!   `*.terrain` source files (spec sec 9.2)
//! - [`TerrainTileDataLoader`]: binary loader producing [`TerrainTileData`]
//!   from concatenated `THGT`/`TSPL`/`THOL`/`TDTL` chunks (spec sec 9.4)
//! - [`StoredTerrainData`], [`StoredTerrainLayer`]: TOML descriptor types
//!   the loader deserialises before resolving handles
//!
//! Later slices add the ECS streaming systems, GPU upload, clipmap
//! rendering, Rapier collider sync, authoring tools, and the C# wrappers.
//! LZ4 decompression of tile blobs (spec sec 9.4) is deferred to the
//! streaming-system slice that wires the asset I/O end-to-end.

/// Hard upper bound on per-tile vertex resolution.
///
/// The spec table caps practical authoring at 1025 vertices per edge.
/// `8192` leaves four doublings of headroom while bounding the
/// worst-case [`HoleMask`] allocation to a few megabytes. Every
/// resolution-bearing public constructor and decoder rejects values
/// outside `1..=MAX_RESOLUTION` so a malformed or hostile asset
/// cannot drive an `OOM`-class allocation.
pub const MAX_RESOLUTION: u32 = 8192;

/// Hard upper bound on tile grid axis count. `1024 * 1024 = ~1M tiles`
/// is already past any sane terrain budget; values past this cap would
/// let a malformed `terrain.toml` make `spawn_tiles_for_terrain`
/// allocate billions of entities. Enforced by [`loader::TerrainDataLoader`].
pub const MAX_GRID_AXIS: u32 = 1024;

/// Hard upper bound on clipmap LOD levels. Per
/// [`clipmap::compute_clipmap_state`] each ring scales by `1 << level`;
/// `level >= 32` would overflow the shift. The spec defaults to 6.
pub const MAX_CLIPMAP_LEVELS: u32 = 16;

/// Returns `true` for terrain heightmap resolutions of the form
/// `2^n + 1`, e.g. 129, 257, 513, or 1025. This is the authored
/// asset shape required by the spec so neighboring tiles can share
/// edge vertices exactly.
pub fn is_power_of_two_plus_one_resolution(resolution: u32) -> bool {
    resolution >= 2 && (resolution - 1).is_power_of_two()
}

pub mod authoring;
pub mod blend;
pub mod clipmap;
pub mod components;
pub mod data;
pub mod debug;
#[cfg(test)]
mod gpu_golden;
pub mod gpu_storage;
pub mod grid_mesh;
pub mod hole_mask;
pub mod layer;
pub mod layer_upload;
pub mod loader;
pub mod node_descriptor;
#[cfg(feature = "physics-3d")]
pub mod physics;
pub mod pipeline;
pub mod plugin;
pub mod query;
pub mod render;
pub mod render_plugin;
pub mod render_resources;
pub mod stored;
pub mod streaming;
pub mod tile_loader;
pub mod upload;
pub mod upload_system;
pub mod view_buffer;

pub use authoring::{persist_path, persist_tile_edits_system};
pub use blend::{height_blend, BLEND_RANGE, MAX_LAYERS};
pub use clipmap::{
    compute_clipmap_state, ring_vertex_positions, snap_to_grid, ClipmapRingInstance, ClipmapState,
};
pub use components::{StreamingConfig, Terrain, TerrainTile, TexelRect, TileState};
pub use data::{HeightmapFormat, TerrainData, TerrainTileData};
pub use debug::{TerrainDebugSettings, TerrainRenderSettings};
pub use gpu_storage::{
    allocate_terrain_gpu_storage_system, SlotError, TerrainGpuStorage, DEFAULT_LAYER_RESOLUTION,
    MIN_TILE_CAPACITY,
};
pub use grid_mesh::{ClipmapGridMesh, MAX_BASE_RESOLUTION, MIN_BASE_RESOLUTION};
pub use hole_mask::{HoleMask, HoleMaskError, HoleMaskOutOfBounds, RawHoleMask};
pub use layer::TerrainLayer;
pub use layer_upload::upload_terrain_layer_textures_system;
pub use loader::{
    TerrainDataLoader, ACACIA_TERRAIN_DIR_SUFFIX, ACACIA_TERRAIN_HEADER_FILE,
    ACACIA_TERRAIN_TILES_DIR, ACACIA_TERRAIN_TILE_STEM,
};
pub use node_descriptor::register_terrain_descriptor;
#[cfg(feature = "physics-3d")]
pub use physics::{
    create_terrain_collider, create_terrain_physics_props, sync_terrain_colliders_system,
    tile_collider_origin, TerrainCollider,
};
pub use plugin::TerrainPlugin;
pub use query::{
    is_hole_at_world_xz, raycast_terrain, sample_height_bilinear, sample_height_nearest,
    sample_normal_central_difference, try_sample_height_with_holes, try_sample_normal_world_xz,
    try_sample_splat_world_xz, try_sample_terrain_height_world_xz, TerrainRaycastHit,
    TileSampleData, TileSplatSample,
};
pub use render::{
    resources as render_resource_names, TerrainDebugLodFeature, TerrainGBufferFeature,
    TerrainShadowFeature, TERRAIN_DEBUG_LOD_PASS, TERRAIN_GBUFFER_PASS, TERRAIN_SHADOW_PASS,
};
pub use render_plugin::TerrainRenderPlugin;
pub use render_resources::{
    prepare_terrain_render_resources_system, register_lazy_init_system, TerrainRenderResources,
};
pub use stored::{
    StoredDirectoryTerrainData, StoredDirectoryTerrainLayer, StoredPhysicsSection,
    StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer,
};
pub use streaming::{
    camera_tile_xz_distance, despawn_orphaned_terrain_tiles_system, estimated_tile_memory_bytes,
    evaluate_tile_transition, spawn_tiles_for_terrain, terrain_streaming_system, TileTransition,
};
pub use tile_loader::{
    decompress_tile_if_wrapped, wrap_lz4, TerrainTileDataLoader, TileBlobError,
    LZ4_MAX_DECOMPRESSED_BYTES, LZ4_WRAPPER_MAGIC,
};
pub use upload::{
    heightmap_mip_levels_for, splatmap_layer_index, upload_tile_heightmap,
    upload_tile_heightmap_mip, upload_tile_heightmap_rect, upload_tile_splatmap_chunk,
    upload_tile_splatmap_chunk_rect, SPLATMAP_CHUNKS_PER_TILE,
};
pub use upload_system::upload_active_tiles_system;
pub use view_buffer::prepare_terrain_view_uniform_system;

// ---------------------------------------------------------------------------
// WGSL shader sources.
// ---------------------------------------------------------------------------
//
// Spec the design notes §11 lists 5 shader files: `terrain_common.wgsl`
// (shared types), `terrain_vertex.wgsl`, `terrain_fragment.wgsl`,
// `terrain_shadow.wgsl`, `terrain_debug.wgsl`. WGSL has no `#include`,
// so the four entry-point modules consume `terrain_common.wgsl` by
// concatenation at compile time via the constants below.
//
// The naga-based parse/validate test (`tests/shader_parse.rs`) runs
// each composed module through `naga::front::wgsl::parse_str` and the
// validator with all capabilities enabled. A WGSL syntax error or a
// drift in the bind-group layout fails the test without needing a GPU.

/// Shared types and helpers consumed by every other terrain shader.
pub const TERRAIN_COMMON_WGSL: &str = include_str!("shaders/terrain/terrain_common.wgsl");

/// Composed GBuffer pipeline source (common + vertex + fragment).
pub const TERRAIN_GBUFFER_WGSL: &str = concat!(
    include_str!("shaders/terrain/terrain_common.wgsl"),
    include_str!("shaders/terrain/terrain_vertex.wgsl"),
    include_str!("shaders/terrain/terrain_fragment.wgsl"),
);

/// Composed shadow pipeline source (common + shadow).
pub const TERRAIN_SHADOW_WGSL: &str = concat!(
    include_str!("shaders/terrain/terrain_common.wgsl"),
    include_str!("shaders/terrain/terrain_shadow.wgsl"),
);

/// Composed debug pipeline source (common + debug).
pub const TERRAIN_DEBUG_WGSL: &str = concat!(
    include_str!("shaders/terrain/terrain_common.wgsl"),
    include_str!("shaders/terrain/terrain_debug.wgsl"),
);
