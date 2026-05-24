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
//   Group 1 binding 1 : array<RingInstance> (storage, length = clipmap levels)
//   Group 1 binding 2 : array<LayerParams>  (storage, length = num_layers,
//                                            indexed by splatmap channel)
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
    _grid_pad: vec2<u32>,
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

// NOTE: the hole-mask read helper is intentionally NOT a function.
// WGSL function arguments cannot take `ptr<storage, ..., read>` (naga
// rejects this with InvalidArgumentPointerSpace). The fragment shader
// inlines the bit check at the use site once slice 5b wires the
// hole-mask buffer binding and adds `discard` support.
