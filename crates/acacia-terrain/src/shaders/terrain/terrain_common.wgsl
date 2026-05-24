// Shared declarations for the terrain shader family.
//
// Spec the design notes §11.1. Every terrain entry point includes this
// file via the shader preprocessor before its own contents — so the
// uniform layout, push-constant layout, and helper functions stay in
// one place.
//
// Bindings:
//   Group 0 binding 0 : ViewUniform (shared with the mesh / sprite passes)
//   Group 1 binding 0 : TerrainFrameUniform (camera_world_xz, base_resolution,
//                                            num_layers, height_range, ...)
//   Group 1 binding 1 : RingPushConstants  (uniform, dynamic offset selects ring)
//   Group 1 binding 2 : LayerParamsArray   (uniform, array<LayerParams, 16>,
//                                            indexed by splatmap channel;
//                                            entries past frame.num_layers
//                                            are unused)
//   Group 2 binding 0 : heightmap texture array (R16Unorm or R32Float)
//   Group 2 binding 1 : heightmap sampler
//   Group 2 binding 2 : splatmap texture array (RGBA8Unorm)
//   Group 2 binding 3 : splatmap sampler
//   Group 2 binding 4 : layer albedo texture array
//   Group 2 binding 5 : layer normal texture array
//   Group 2 binding 6 : layer albedo / normal sampler
//   Group 2 binding 7 : tile slot map (array<u32>, length = grid_w * grid_h,
//                                      each entry is the heightmap array-layer
//                                      slot for tile (idx % grid_w, idx / grid_w),
//                                      or SLOT_MAP_UNLOADED for unloaded tiles)
//   Group 2 binding 8 : hole-mask buffer (array<u32>, length =
//                                         tile_capacity * hole_mask_words_per_slot;
//                                         packed per-vertex hole bits, row-major
//                                         within each tile slot. Bit i for vertex
//                                         (i % res, i / res) is the high-order
//                                         bit when set. Fragment-only — vertex
//                                         displacement does not consume this.)
//
// The exact group/binding numbers are mirrored in `pipeline.rs` so a
// drift in either file causes the shader_parse test to fail.

struct ViewUniform {
    view_projection: mat4x4<f32>,
    camera_world: vec4<f32>,
};

struct TerrainFrameUniform {
    // (terrain world XZ origin, tile_world_size, base_resolution as f32)
    origin: vec2<f32>,
    tile_world_size: f32,
    base_resolution: f32,
    // height range (min, max) used for R16Unorm decoding
    height_min: f32,
    height_max: f32,
    // number of layers actually in use (1..=16). The fragment shader
    // iterates this many channels through the splatmaps.
    num_layers: u32,
    // heightmap format: 0 = R16Unorm, 1 = R32Float.
    heightmap_format: u32,
    // Tile grid dimensions [width, height]. The vertex shader
    // bounds-checks `tile_coord = floor((world_xz - origin) /
    // tile_world_size)` against this before indexing the slot map.
    grid_size: vec2<u32>,
    // Number of u32 words in the hole-mask storage buffer per tile
    // slot. Equal to `ceil(heightmap_resolution^2 / 32)`. The
    // fragment shader uses `slot * hole_mask_words_per_slot` as the
    // base offset for the tile's hole bits.
    hole_mask_words_per_slot: u32,
    _frame_pad: u32,
};

// Sentinel value in the slot map for "no tile loaded here". The
// vertex shader falls back to height_min (a degenerate flat
// surface at the bottom of the height range) when it reads this.
const SLOT_MAP_UNLOADED: u32 = 0xFFFFFFFFu;

struct RingInstance {
    // XZ corner of the ring (snapped to its own texel grid). The vertex
    // shader adds (grid_x, grid_y) * cell_scale to get the world-space
    // position before sampling the heightmap.
    world_offset: vec2<f32>,
    cell_scale: f32,
    lod_level: u32,
    // UV slot into the heightmap texture array (tile (x, y) coord at this
    // ring's centre) plus a scale factor for sub-tile sampling.
    heightmap_uv_offset: vec2<f32>,
    heightmap_uv_scale: vec2<f32>,
};

struct LayerParams {
    // UV tiling scale in world units per texture repeat.
    tiling: vec2<f32>,
    // Default roughness (used when no roughness map is bound).
    roughness: f32,
    // Height-weighted blend bias in [0, 1].
    height_scale: f32,
};

// Uniform-buffer wrapper for the per-terrain layer params array.
// The fragment shader reads `params[i]` for `i in 0..frame.num_layers`;
// entries past `num_layers` are unused. Total size: 16 layers x
// 16 bytes = 256 bytes (one std140 alignment unit). Mirrors
// `pipeline::LayerParamsUniform` in Rust.
struct LayerParamsArray {
    params: array<LayerParams, 16>,
};

// Soft-threshold band around the dominant `height + weight` value
// used by the height-weighted blend. Layers whose combined value is
// within this band of the maximum receive a non-zero blended weight;
// the rest are squashed to zero so the dominant layer "punches
// through" instead of fading linearly. Mirrors `BLEND_RANGE` in
// `crate::blend` (see `terrain_fragment.wgsl::height_blend`).
const HEIGHT_BLEND_RANGE: f32 = 0.2;

// ---------------------------------------------------------------------------
// Helper functions
// ---------------------------------------------------------------------------

// Sample the heightmap at the given UV and tile-array slot, returning the
// world-space height in metres.
fn sample_height(uv: vec2<f32>, slot: u32, tex: texture_2d_array<f32>, samp: sampler, frame: TerrainFrameUniform) -> f32 {
    // textureSampleLevel with explicit LOD 0 — heightmap mip selection is
    // driven by the streaming layer, not the GPU's automatic gradient.
    let raw = textureSampleLevel(tex, samp, uv, i32(slot), 0.0).r;
    if (frame.heightmap_format == 0u) {
        // R16Unorm -> world height via height_range
        return frame.height_min + raw * (frame.height_max - frame.height_min);
    }
    return raw;
}

// Snap a world-space XZ coordinate to a multiple of `cell_scale`. Used by
// the vertex shader to align ring vertices to their own texel grid even
// when the camera moves continuously.
fn snap_to_grid_2(v: vec2<f32>, cell_scale: f32) -> vec2<f32> {
    return floor(v / vec2<f32>(cell_scale, cell_scale)) * cell_scale;
}

// Number of splatmap chunks reserved per tile slot. Mirrors
// `crate::upload::SPLATMAP_CHUNKS_PER_TILE`. The splatmap texture
// array allocates `tile_capacity * SPLATMAP_CHUNKS_PER_SLOT` layers;
// chunk `c` of tile slot `s` lives at array layer
// `s * SPLATMAP_CHUNKS_PER_SLOT + c` (see
// `crate::upload::splatmap_layer_index`). The fragment shader uses
// this constant to translate `(slot, chunk) -> array layer`.
const SPLATMAP_CHUNKS_PER_SLOT: u32 = 4u;

// Compute the splatmap array-layer index for `(tile_slot, chunk)`.
// Mirrors the Rust helper `crate::upload::splatmap_layer_index` so a
// drift between CPU and GPU indexing fails the splatmap regression
// tests immediately.
fn splatmap_array_layer(slot: u32, chunk: u32) -> u32 {
    return slot * SPLATMAP_CHUNKS_PER_SLOT + chunk;
}

// Translate a world-space XZ position to (tile_coord, within-tile UV)
// using the terrain's origin + tile_world_size. Returns a degenerate
// (negative) coord for positions outside the grid so the caller can
// short-circuit to the fallback height.
//
// Shared across stages: the vertex shader calls this to choose the
// heightmap array slot for displacement, and the fragment shader
// calls it for per-pixel splatmap / hole / normal sampling. Lives in
// `terrain_common.wgsl` so both `terrain_vertex.wgsl` and
// `terrain_fragment.wgsl` see the same definition without
// duplicating the helper. Only references `frame` (declared by every
// entry-point file), so the shadow / debug shaders that don't bind
// the slot map still compile cleanly.
struct TileLookup {
    tile_coord: vec2<i32>,
    tile_uv: vec2<f32>,
};

fn lookup_tile(world_xz: vec2<f32>) -> TileLookup {
    let terrain_local = world_xz - frame.origin;
    let tile_size = frame.tile_world_size;
    let scaled = terrain_local / tile_size;
    let tile_f = floor(scaled);
    var out: TileLookup;
    out.tile_coord = vec2<i32>(tile_f);
    out.tile_uv = scaled - tile_f;
    return out;
}

// NOTE: the hole-mask read helper is intentionally NOT a function.
// WGSL function arguments cannot take `ptr<storage, ..., read>` (naga
// rejects this with InvalidArgumentPointerSpace). The fragment shader
// inlines the bit check at the use site against the `hole_mask_buffer`
// binding (group 2 binding 8). The bit-packing layout mirrors
// `crate::hole_mask::HoleMask`: vertex `(vx, vy)` -> linear index
// `vy * resolution + vx`, word `index / 32`, bit `index % 32`. The
// per-slot base offset is `slot * frame.hole_mask_words_per_slot`.
