//! Terrain authoring runtime for Acacia.
//!
//! This crate implements heightmap-based terrain.
//! The system is built in slices. Landed so far:
//!
//! - [`HoleMask`]: packed bit-array of per-vertex hole flags
//! - [`TerrainLayer`]: material layer description used by the splatmap blend
//! - [`TerrainData`], [`TerrainTileData`], [`HeightmapFormat`]: pure data
//!   model for terrain assets and per-tile binary payloads
//! - [`Terrain3D`]: root ECS component referencing a [`TerrainData`] asset
//! - [`StreamingConfig`], [`TileState`]: streaming inputs and the per-tile
//!   lifecycle enum (state machine wiring lands with the streaming slice)
//! - [`TerrainDataLoader`]: binary-value loader producing [`TerrainData`]
//!   from baked `acacia.terrain.terraindata` payloads
//! - [`TerrainTileDataLoader`]: binary loader producing [`TerrainTileData`]
//!   from the shared typed payload envelope
//! - [`StoredTerrainData`], [`StoredTerrainLayer`], [`StoredTerrainTile`]:
//!   baked descriptor types validated by importer and loader alike

#![forbid(unsafe_code)]

/// Hard upper bound on per-tile vertex resolution.
///
/// Practical authoring caps at 1025 vertices per edge.
/// `8192` leaves four doublings of headroom while bounding the
/// worst-case [`HoleMask`] allocation to a few megabytes. Every
/// resolution-bearing public constructor and decoder rejects values
/// outside `1..=MAX_RESOLUTION` so a malformed or hostile asset
/// cannot drive an `OOM`-class allocation.
pub const MAX_RESOLUTION: u32 = 8192;

/// Hard upper bound on tile grid axis count. `1024 * 1024 = ~1M tiles`
/// is already past any sane terrain budget; values past this cap would
/// let a malformed terrain asset make `spawn_tiles_for_terrain`
/// allocate billions of entities. Enforced by [`stored::validate_stored_terrain_data`].
pub const MAX_GRID_AXIS: u32 = 1024;

/// Hard upper bound on clipmap LOD levels. Per
/// [`clipmap::compute_clipmap_state`] each ring scales by `1 << level`;
/// `level >= 32` would overflow the shift. The default is 6.
pub const MAX_CLIPMAP_LEVELS: u32 = 16;

/// Hard lower bound on `Terrain3D::clipmap_base_resolution`.
///
/// A single cell (one quad) is the minimum useful ring; values below
/// `2` produce no triangles. Grid-mesh constructors clamp inputs up to
/// this floor so a malformed `terrain.toml` cannot turn the draw loop
/// into a no-op silently, and the script setter rejects them.
pub const MIN_BASE_RESOLUTION: u32 = 2;

/// Hard upper bound on `Terrain3D::clipmap_base_resolution`.
///
/// `1024 * 1024 = ~1M` vertices per ring is already past any sane
/// clipmap configuration (the default is 64). Capping at this
/// limit bounds the worst-case index buffer to ~24 MiB (`u32` * 6 *
/// 1023^2). Grid-mesh constructors clamp inputs down so a malformed or
/// adversarial asset cannot drive an OOM-class allocation, and the
/// script setter rejects them.
pub const MAX_BASE_RESOLUTION: u32 = 1024;

/// Returns `true` for terrain heightmap resolutions of the form
/// `2^n + 1`, e.g. 129, 257, 513, or 1025. This is the authored
/// asset shape required so neighboring tiles can share
/// edge vertices exactly.
pub fn is_power_of_two_plus_one_resolution(resolution: u32) -> bool {
    resolution >= 2 && (resolution - 1).is_power_of_two()
}

#[cfg(all(feature = "authoring", feature = "terrain3d"))]
pub mod authoring;
#[cfg(feature = "terrain3d")]
pub mod blend;
#[cfg(feature = "terrain3d")]
pub mod clipmap;
#[cfg(feature = "terrain3d")]
pub mod components;
#[cfg(feature = "terrain3d")]
pub mod data;
#[cfg(feature = "terrain3d")]
pub mod data_loader;
#[cfg(feature = "render-3d")]
pub mod debug;
#[cfg(feature = "terrain3d")]
pub mod engine;
#[cfg(feature = "terrain3d")]
mod error;
#[cfg(feature = "render-3d")]
mod forward;
#[cfg(feature = "render-3d")]
pub mod gpu_storage;
#[cfg(feature = "render-3d")]
pub mod grid_mesh;
#[cfg(feature = "terrain3d")]
pub mod heightmap;
#[cfg(feature = "terrain3d")]
pub mod hole_mask;
#[cfg(feature = "terrain3d")]
pub mod layer;
#[cfg(feature = "render-3d")]
pub mod layer_upload;
#[cfg(feature = "terrain3d")]
pub mod node_descriptor;
#[cfg(all(feature = "physics-3d", feature = "terrain3d"))]
pub mod physics;
#[cfg(feature = "render-3d")]
pub mod pipeline;
#[cfg(feature = "terrain3d")]
pub mod plugin;
#[cfg(feature = "terrain3d")]
pub mod query;
#[cfg(feature = "render-3d")]
pub mod render;
#[cfg(feature = "render-3d")]
pub mod render_plugin;
#[cfg(feature = "render-3d")]
pub mod render_resources;
#[cfg(all(feature = "native-scripts", feature = "terrain3d"))]
mod script_world;
#[cfg(feature = "terrain3d")]
pub mod stored;
#[cfg(feature = "terrain3d")]
pub mod streaming;
#[cfg(feature = "terrain3d")]
pub mod tile_content;
#[cfg(feature = "terrain3d")]
pub mod tile_loader;
#[cfg(feature = "render-3d")]
pub mod upload;
#[cfg(feature = "render-3d")]
pub mod upload_system;
#[cfg(feature = "render-3d")]
pub mod view_buffer;

#[cfg(feature = "terrain3d")]
pub use blend::{BLEND_RANGE, MAX_LAYERS, height_blend};
#[cfg(feature = "terrain3d")]
pub use clipmap::{ClipmapRingInstance, ClipmapState, compute_clipmap_state, ring_vertex_positions, snap_to_grid};
#[cfg(feature = "terrain3d")]
pub use components::{StreamingConfig, Terrain3D, TerrainStreamingSource, TerrainTile, TexelRect, TileState};
#[cfg(feature = "terrain3d")]
pub use data::{TerrainData, TerrainTileData};
#[cfg(feature = "terrain3d")]
pub use data_loader::TerrainDataLoader;
#[cfg(feature = "render-3d")]
pub use debug::{TerrainDebugSettings, TerrainRenderSettings};
#[cfg(feature = "terrain3d")]
pub use error::Terrain3DError;
#[cfg(feature = "render-3d")]
pub use gpu_storage::{
    DEFAULT_LAYER_RESOLUTION, MIN_TILE_CAPACITY, SlotError, TerrainGpuStorage, allocate_terrain_gpu_storage_system,
    drain_terrain_gpu_release_queue_system,
};
#[cfg(feature = "render-3d")]
pub use grid_mesh::ClipmapGridMesh;
#[cfg(feature = "terrain3d")]
pub use heightmap::write_heights_region;
#[cfg(feature = "terrain3d")]
pub use hole_mask::{HoleMask, HoleMaskError, HoleMaskOutOfBounds, RawHoleMask};
#[cfg(feature = "terrain3d")]
pub use layer::TerrainLayer;
#[cfg(feature = "render-3d")]
pub use layer_upload::upload_terrain_layer_textures_system;
#[cfg(feature = "terrain3d")]
pub use node_descriptor::register_terrain_descriptor;
#[cfg(all(feature = "physics-3d", feature = "terrain3d"))]
pub use physics::{
    TerrainCollider, create_terrain_collider, create_terrain_physics_props, sync_terrain_colliders_system,
    tile_collider_origin,
};
#[cfg(feature = "terrain3d")]
pub use plugin::TerrainPlugin3D;
#[cfg(feature = "terrain3d")]
pub use query::{
    TerrainRaycastHit, TerrainSurface, TileSampleData, TileSplatSample, is_hole_at_world_xz, raycast_terrain,
    sample_height_bilinear, sample_height_nearest, sample_normal_central_difference, try_sample_height_with_holes,
    try_sample_normal_world_xz, try_sample_splat_world_xz, try_sample_terrain_height_world_xz,
};
#[cfg(feature = "render-3d")]
pub use render::{
    AcaciaTerrainDebugLodFeature, AcaciaTerrainGBufferFeature, AcaciaTerrainShadowFeature, TERRAIN_DEBUG_LOD_PASS,
    TERRAIN_GBUFFER_PASS, TERRAIN_SHADOW_PASS, resources as render_resource_names,
};
#[cfg(feature = "render-3d")]
pub use render_plugin::TerrainRenderPlugin3D;
#[cfg(feature = "render-3d")]
pub use render_resources::{
    TerrainRenderResources, prepare_terrain_render_resources_system, register_lazy_init_system,
};
#[cfg(all(feature = "native-scripts", feature = "terrain3d"))]
pub use script_world::TerrainHit;
#[cfg(feature = "terrain3d")]
pub use stored::{
    StoredPhysicsSection, StoredTerrainData, StoredTerrainHeader, StoredTerrainLayer, StoredTerrainTile,
    TerrainDataValidationError, validate_stored_header, validate_stored_physics, validate_stored_terrain_data,
};
#[cfg(feature = "terrain3d")]
pub use streaming::{
    TerrainGpuReleaseQueue, TileTransition, camera_tile_xz_distance, despawn_orphaned_terrain_tiles_system,
    estimated_tile_memory_bytes, evaluate_tile_transition, nearest_source_xz_distance, spawn_tiles_for_terrain,
    terrain_streaming_system, terrain_streaming_system_with_sources,
};
#[cfg(feature = "terrain3d")]
pub use tile_content::{TerrainTileContent, TerrainTileError};
#[cfg(feature = "terrain3d")]
pub use tile_loader::{loader::TerrainTileDataLoader, payload::TileBlobError};
#[cfg(feature = "render-3d")]
pub use upload::{
    SPLATMAP_CHUNKS_PER_TILE, heightmap_mip_levels_for, splatmap_layer_index, upload_tile_heightmap,
    upload_tile_heightmap_mip, upload_tile_heightmap_rect, upload_tile_splatmap_chunk, upload_tile_splatmap_chunk_rect,
};
#[cfg(feature = "render-3d")]
pub use upload_system::upload_active_tiles_system;
#[cfg(feature = "render-3d")]
pub use view_buffer::prepare_terrain_view_uniform_system;

// ---------------------------------------------------------------------------
// WGSL shader sources.
// ---------------------------------------------------------------------------
//
// The terrain has 5 shader files: `terrain_common.wgsl`
// (shared types), `terrain_vertex.wgsl`, `terrain_fragment.wgsl`,
// `terrain_shadow.wgsl`, `terrain_debug.wgsl`. WGSL has no `#include`,
// so the four entry-point modules consume `terrain_common.wgsl` by
// concatenation at compile time via the constants below.
//
// Every composed module is declared in [`TERRAIN_SHADER_VARIANTS`],
// the crate's shader variant registry. `tests/integration/shader_parse.rs`
// walks the registry through `acacia_shader::validate_variant_set`, which
// runs the same naga parse + full validation the runtime variant
// cache performs. A WGSL syntax error or a drift in the bind-group
// layout fails the test without needing a GPU.

/// Shared types and helpers consumed by every other terrain shader.
#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
pub const TERRAIN_COMMON_WGSL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_common.wgsl"));

/// Composed GBuffer pipeline source (common + vertex + fragment).
#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
pub const TERRAIN_GBUFFER_WGSL: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_common.wgsl")),
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_vertex.wgsl")),
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_fragment.wgsl")),
);

/// Composed shadow pipeline source (common + shadow).
#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
pub const TERRAIN_SHADOW_WGSL: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_common.wgsl")),
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_shadow.wgsl")),
);

/// Composed debug pipeline source (common + debug).
#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
pub const TERRAIN_DEBUG_WGSL: &str = concat!(
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_common.wgsl")),
    include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_debug.wgsl")),
);

#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
const TERRAIN_FORWARD_WGSL: &str = include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_forward.wgsl"));

/// Every WGSL module this crate feeds to wgpu, as statically enumerable
/// shader variant sets.
///
/// The composed constants above already resolve their `terrain_common.wgsl`
/// concatenation at compile time, so each module registers as a single
/// static variant: no includes, one empty define set. The `root_path`
/// values are virtual paths naming the composition; diagnostics spans refer
/// to lines of the composed module.
///
/// `tests/integration/shader_parse.rs` validates every entry through
/// `acacia_shader::validate_variant_set`; AOT staging enumerates this
/// registry to learn the crate's full shader surface without scanning
/// source.
#[cfg(all(feature = "shader-authoring", feature = "render-3d"))]
pub const TERRAIN_SHADER_VARIANTS: &[acacia_shader::ShaderVariantSet] = &[
    acacia_shader::ShaderVariantSet {
        name: "terrain_forward",
        root_path: "shaders/terrain/terrain_forward.wgsl",
        root_source: TERRAIN_FORWARD_WGSL,
        includes: &[
            (
                "shaders/light/cloud_shadow_types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/cloud_shadow_types.wgsl")),
            ),
            (
                "shaders/pbr/shading/cloud_shadow.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/cloud_shadow.wgsl")),
            ),
            (
                "shaders/pbr/shading/cookies.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/cookies.wgsl")),
            ),
            (
                "shaders/pbr/shading/lightmaps.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/lightmaps.wgsl")),
            ),
            (
                "shaders/pbr/shading/lookup.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/lookup.wgsl")),
            ),
            (
                "shaders/pbr/shading/probes.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/probes.wgsl")),
            ),
            (
                "shaders/common/uniforms.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/uniforms.wgsl")),
            ),
            (
                "shaders/public/render/camera.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/public/render/camera.wgsl")),
            ),
            (
                "shaders/light/types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/types.wgsl")),
            ),
            (
                "shaders/public/render/environment.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/public/render/environment.wgsl")),
            ),
            (
                "shaders/light/clusters.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/clusters.wgsl")),
            ),
            (
                "shaders/light/cluster_types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/cluster_types.wgsl")),
            ),
            (
                "shaders/light/reflection_types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/reflection_types.wgsl")),
            ),
            (
                "shaders/pbr/lighting_shadows.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/lighting_shadows.wgsl")),
            ),
            (
                "shaders/pbr/shading/direct.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/direct.wgsl")),
            ),
            (
                "shaders/pbr/shading/area.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/area.wgsl")),
            ),
            (
                "shaders/pbr/shading/indirect.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/indirect.wgsl")),
            ),
            (
                "shaders/pbr/shading/reflections.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/reflections.wgsl")),
            ),
            (
                "shaders/pbr/shading/sky.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/sky.wgsl")),
            ),
            (
                "shaders/common/sh_l2.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/sh_l2.wgsl")),
            ),
            (
                "shaders/common/gbuffer_codec.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_codec.wgsl")),
            ),
            (
                "shaders/common/gbuffer_output.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_output.wgsl")),
            ),
            (
                "shaders/light/shadow_types.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/shadow_types.wgsl")),
            ),
            (
                "shaders/light/data.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/light/data.wgsl")),
            ),
            (
                "shaders/pbr/brdf.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/brdf.wgsl")),
            ),
            (
                "shaders/common/gbuffer_header.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_header.wgsl")),
            ),
            (
                "shaders/pbr/shading/surface.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/surface.wgsl")),
            ),
            (
                "shaders/pbr/shading/shadows.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/shadows.wgsl")),
            ),
            (
                "shaders/pbr/shading/hair.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/hair.wgsl")),
            ),
            (
                "shaders/pbr/diffusion_profile.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/diffusion_profile.wgsl")),
            ),
            (
                "shaders/pbr/shading/punctual.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/pbr/shading/punctual.wgsl")),
            ),
            (
                "shaders/common/math.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/math.wgsl")),
            ),
            (
                "shaders/common/constants.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/constants.wgsl")),
            ),
            (
                "shaders/terrain/terrain_common.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_common.wgsl")),
            ),
            (
                "shaders/terrain/terrain_vertex.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_vertex.wgsl")),
            ),
            (
                "shaders/terrain/terrain_fragment.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/terrain/terrain_fragment.wgsl")),
            ),
        ],
        define_sets: &[
            &["TERRAIN_FORWARD"],
            &["TERRAIN_FORWARD", "HAS_SHADOWS"],
            &["TERRAIN_FORWARD", "HAS_COOKIES"],
            &["TERRAIN_FORWARD", "HAS_SHADOWS", "HAS_COOKIES"],
        ],
    },
    acacia_shader::ShaderVariantSet {
        name: "terrain_gbuffer",
        root_path: "shaders/terrain/terrain_gbuffer.wgsl",
        root_source: TERRAIN_GBUFFER_WGSL,
        includes: &[
            (
                "shaders/common/gbuffer_codec.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_codec.wgsl")),
            ),
            (
                "shaders/common/gbuffer_header.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_header.wgsl")),
            ),
            (
                "shaders/common/gbuffer_output.wgsl",
                include_str!(concat!(env!("OUT_DIR"), "/shaders/common/gbuffer_output.wgsl")),
            ),
        ],
        define_sets: &[&[]],
    },
    acacia_shader::ShaderVariantSet {
        name: "terrain_shadow",
        root_path: "terrain/terrain_shadow.wgsl",
        root_source: TERRAIN_SHADOW_WGSL,
        includes: &[],
        define_sets: &[&[]],
    },
    acacia_shader::ShaderVariantSet {
        name: "terrain_debug",
        root_path: "terrain/terrain_debug.wgsl",
        root_source: TERRAIN_DEBUG_WGSL,
        includes: &[],
        define_sets: &[&[]],
    },
];

pub mod script;

#[cfg(all(test, feature = "render-3d", feature = "shader-authoring"))]
#[path = "tests/gpu/mod.rs"]
mod gpu_tests;
