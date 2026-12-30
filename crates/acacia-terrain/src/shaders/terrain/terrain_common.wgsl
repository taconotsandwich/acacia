// Shared declarations for the terrain shader family.
//
// Every terrain entry point includes this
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
//   Group 2 binding 9 : precomputed normal map (texture_2d_array<f32>; per-tile
//                                         world-space normals — one slot per
//                                         resident tile, same array-layer
//                                         indexing as the heightmap. Sampled
//                                         only by the vertex stage when
//                                         `frame.use_precomputed_normals == 1u`
//                                         and passed as a flat varying to the
//                                         fragment, which then skips the
//                                         central-difference gradient:
//                                         `TERRAIN_PRECOMPUTED_NORMALS`.)
//
// The exact group/binding numbers are mirrored in `pipeline.rs` so a
// drift in either file causes the shader_parse test to fail.

#ifdef TERRAIN_FORWARD
const TERRAIN_FRAME_GROUP: u32 = 2u;
const TERRAIN_TEXTURE_GROUP: u32 = 3u;
#else
const TERRAIN_FRAME_GROUP: u32 = 1u;
const TERRAIN_TEXTURE_GROUP: u32 = 2u;
#endif

struct ViewUniform {
    view_projection: mat4x4<f32>,
    camera_world: vec4<f32>,
};

struct RingPushConstants {
    world_offset: vec2<f32>,
    cell_scale: f32,
    lod_level: u32,
    heightmap_uv_offset: vec2<f32>,
    heightmap_uv_scale: vec2<f32>,
    base_resolution: u32,
    is_outermost: u32,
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
    // Triplanar projection toggle (0 = off, 1 = on).
    // When on the fragment shader projects layer textures along the
    // world XY / XZ / YZ planes and blends by `abs(normal)`. When
    // off the fragment falls back to the XZ planar sample so flat
    // terrain pays only one texture sample per layer.
    enable_triplanar: u32,
    // `abs(normal.y)` above which the fragment falls back to planar
    // XZ sampling even when `enable_triplanar` is set. Default 0.5
    // — only fragments with slope past ~60° from horizontal go
    // triplanar.
    triplanar_threshold: f32,
    // `pow(blend, sharpness)` exponent applied to the per-axis
    // triplanar weights so the dominant plane punches through.
    // Range 3-8; default 4.
    triplanar_sharpness: f32,
    // Inline LOD-color overlay toggle (0 = off, 1 = on),
    // `TERRAIN_DEBUG_LOD`. When on the fragment shader mixes the
    // final albedo with a per-LOD tint (blue / green / red / ...)
    // at 30/70 (tint/real) so the ring boundaries pop out visually
    // without losing the underlying terrain colour. Distinct from
    // the dedicated `terrain_debug.wgsl` pipeline, which replaces
    // the terrain entirely with the ring colour.
    debug_lod_overlay: u32,
    // Width of the LOD transition band as a fraction of the current
    // ring's full edge length. The vertex shader blends the height
    // sample between this ring's resolution and the next-coarser
    // ring's resolution across this band so vertices near the ring
    // boundary do not pop discontinuously as the camera moves
    // between LOD levels.
    // Default 0.1. The outermost ring (RingPushConstants.is_outermost
    // == 1u) skips the blend.
    lod_transition_width: f32,
    // `TERRAIN_PRECOMPUTED_NORMALS` variant flag (0 = off, 1 = on).
    // When on, the vertex shader samples the per-tile normal map at
    // group 2 binding 9 and passes the world-space normal as a flat
    // varying; the fragment shader then uses that normal instead of
    // the central-difference gradient
    // (`TERRAIN_PRECOMPUTED_NORMALS`).
    use_precomputed_normals: u32,
    // The exposure the drawing camera multiplies scene light by before
    // it reaches `hdr`. Only the forward pass reads it; deferred
    // terrain is exposed by the lighting pass.
    pre_exposure: f32,
    // Render layers the terrain belongs to (`RenderLayers` bits), used by
    // forward and deferred direct lighting to filter 3D lights.
    layer_mask: u32,
    // Padding to round the struct to 80 bytes (multiple of 16) for
    // std140 / WGSL uniform-buffer alignment. Mirrors `_frame_pad_2` in Rust.
    _frame_pad_2: u32,
};

// Sentinel value in the slot map for "no tile loaded here". The
// vertex shader falls back to height_min (a degenerate flat
// surface at the bottom of the height range) when it reads this.
const SLOT_MAP_UNLOADED: u32 = 0xFFFFFFFFu;
// Packed tile-slot-map bit layout: `(uploaded_mip << 24u) | slot`.
const TILE_SLOT_MASK: u32 = 0x00FFFFFFu;
const TILE_MIP_SHIFT: u32 = 24u;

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

// Sample the heightmap at the given UV, tile-array slot, and resident mip
// level, returning the world-space height in metres.
fn sample_height(
    uv: vec2<f32>,
    slot: u32,
    mip: u32,
    tex: texture_2d_array<f32>,
    samp: sampler,
    frame: TerrainFrameUniform,
) -> f32 {
    // Explicit mip level from the tile slot map: heightmap mip selection is
    // driven by the streaming layer rather than screen-space derivatives.
    let raw = textureSampleLevel(tex, samp, uv, i32(slot), f32(mip)).r;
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
// Shared across every terrain pipeline (GBuffer, forward, shadow, debug)
// so vertex displacement, shadows, debug LOD, and per-fragment splat /
// hole / normal sampling all resolve the same tile slot and resident mip.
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

// Look up the packed `(mip << 24) | slot` entry for the tile containing
// `world_xz`, or `SLOT_MAP_UNLOADED` outside the grid or for unloaded tiles.
fn lookup_tile_entry(world_xz: vec2<f32>) -> u32 {
    let lookup = lookup_tile(world_xz);
    let gw = i32(frame.grid_size.x);
    let gh = i32(frame.grid_size.y);
    if (lookup.tile_coord.x < 0 || lookup.tile_coord.y < 0
        || lookup.tile_coord.x >= gw || lookup.tile_coord.y >= gh) {
        return SLOT_MAP_UNLOADED;
    }
    let map_index = u32(lookup.tile_coord.y) * frame.grid_size.x + u32(lookup.tile_coord.x);
    return tile_slot_map[map_index];
}

// Look up the unpacked heightmap/splatmap/normal/hole array-layer slot for
// the tile containing `world_xz`, or `SLOT_MAP_UNLOADED` when unloaded.
fn lookup_tile_slot(world_xz: vec2<f32>) -> u32 {
    let entry = lookup_tile_entry(world_xz);
    if (entry == SLOT_MAP_UNLOADED) {
        return SLOT_MAP_UNLOADED;
    }
    return entry & TILE_SLOT_MASK;
}

// Multi-tile heightmap sample: resolves the tile slot and its resident
// heightmap mip level from `tile_slot_map` and samples at the within-tile UV.
// Returns `frame.height_min` for out-of-bounds or unloaded tiles.
fn sample_height_multitile(world_xz: vec2<f32>) -> f32 {
    let entry = lookup_tile_entry(world_xz);
    if (entry == SLOT_MAP_UNLOADED) {
        return frame.height_min;
    }
    let slot = entry & TILE_SLOT_MASK;
    let mip = entry >> TILE_MIP_SHIFT;
    let lookup = lookup_tile(world_xz);
    return sample_height(lookup.tile_uv, slot, mip, heightmap_tex, heightmap_samp, frame);
}

// NOTE: the hole-mask read helper is intentionally NOT a function.
// WGSL function arguments cannot take `ptr<storage, ..., read>` (naga
// rejects this with InvalidArgumentPointerSpace). The fragment shader
// inlines the bit check at the use site against the `hole_mask_buffer`
// binding (group 2 binding 8). The bit-packing layout mirrors
// `crate::hole_mask::HoleMask`: vertex `(vx, vy)` -> linear index
// `vy * resolution + vx`, word `index / 32`, bit `index % 32`. The
// per-slot base offset is `slot * frame.hole_mask_words_per_slot`.

// ---------------------------------------------------------------------------
// Triplanar projection
// ---------------------------------------------------------------------------
//
// Keeps texture detail on steep slopes. Standard convention used here:
//
//     uv_yz = world.yz   (faces +/-X — weighted by |normal.x|)
//     uv_xz = world.xz   (faces +/-Y — weighted by |normal.y|)
//     uv_xy = world.xy   (faces +/-Z — weighted by |normal.z|)
//
//     blend  = pow(abs(normal), sharpness)
//     blend /= blend.x + blend.y + blend.z
//
//     final  = tex(uv_yz) * blend.x
//            + tex(uv_xz) * blend.y
//            + tex(uv_xy) * blend.z
//
// The fragment shader applies this per layer when
// `frame.enable_triplanar == 1u` AND
// `abs(normal.y) < frame.triplanar_threshold` (i.e. the slope is steep
// enough to need it). Flat terrain falls back to the cheap planar XZ
// sample. The blend weights are pure (no bindings), so the helper
// lives here; the texture sampling stays in the fragment file where
// the `texture_2d_array` bindings are declared.

// `pow(abs(normal), sharpness)` normalised so the three weights sum
// to 1.0. Falls back to all-Y when the absolute normal is near zero
// (a degenerate input that should not occur, but keeps the helper
// total-function for naga).
fn triplanar_blend_weights(normal: vec3<f32>, sharpness: f32) -> vec3<f32> {
    let abs_n = abs(normal);
    let raw = pow(max(abs_n, vec3<f32>(1e-4)), vec3<f32>(sharpness));
    let total = raw.x + raw.y + raw.z;
    if (total <= 0.0) {
        return vec3<f32>(0.0, 1.0, 0.0);
    }
    return raw / total;
}

// World-space UV for the +/-X projection plane (faces along the X
// axis sample the world YZ plane). Divided by the layer tiling so
// per-layer `tiling` controls texture repeats per world metre,
// matching the planar XZ convention.
fn triplanar_uv_yz(world_pos: vec3<f32>, tiling: vec2<f32>) -> vec2<f32> {
    return world_pos.yz / tiling;
}

// World-space UV for the +/-Y projection plane (faces along the Y
// axis sample the world XZ plane — same UV the planar fallback uses).
fn triplanar_uv_xz(world_pos: vec3<f32>, tiling: vec2<f32>) -> vec2<f32> {
    return world_pos.xz / tiling;
}

// World-space UV for the +/-Z projection plane (faces along the Z
// axis sample the world XY plane).
fn triplanar_uv_xy(world_pos: vec3<f32>, tiling: vec2<f32>) -> vec2<f32> {
    return world_pos.xy / tiling;
}
