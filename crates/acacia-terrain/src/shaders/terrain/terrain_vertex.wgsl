// Terrain vertex stage.
//
// Spec the design notes §11.2. Each draw call binds one ring's instance
// data via a uniform / push-constant; the vertex stage:
//
// 1. Reconstructs the grid-local (x, y) from @builtin(vertex_index).
//    The CPU mesh is a unit grid of base_resolution * base_resolution
//    triangles; we synthesise positions from the index.
// 2. Snaps to the ring's texel grid (already done in the CPU-side
//    instance data; we just multiply by cell_scale).
// 3. Samples the heightmap to displace Y.
// 4. Outputs clip position + interpolators for the fragment stage.
//
// LOD transition blending (trim strips + height-blend within the
// transition band) is deferred to slice 10 — for slice 5a the vertex
// shader produces a continuous mesh without the seam-smoothing pass.

struct RingPushConstants {
    world_offset: vec2<f32>,
    cell_scale: f32,
    lod_level: u32,
    heightmap_uv_offset: vec2<f32>,
    heightmap_uv_scale: vec2<f32>,
    base_resolution: u32,
};

struct VertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) world_position: vec3<f32>,
    @location(1) heightmap_uv: vec2<f32>,
    @location(2) splatmap_uv: vec2<f32>,
    // Per-draw constant — every vertex of a given ring ships the
    // same `ring.lod_level`. Flat interpolation documents intent
    // and lets the GPU skip the per-fragment barycentric blend.
    // The fragment shader's inline `TERRAIN_DEBUG_LOD` overlay
    // reads this through `apply_lod_overlay` to tint the final
    // albedo per ring (spec §11 `TERRAIN_DEBUG_LOD`).
    @location(3) @interpolate(flat) lod_level: f32,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> frame: TerrainFrameUniform;
@group(1) @binding(1) var<uniform> ring: RingPushConstants;
@group(2) @binding(0) var heightmap_tex: texture_2d_array<f32>;
@group(2) @binding(1) var heightmap_samp: sampler;
@group(2) @binding(7) var<storage, read> tile_slot_map: array<u32>;

// `TileLookup` / `lookup_tile` are defined in `terrain_common.wgsl`
// (referenced here and in `terrain_fragment.wgsl` — both stages do
// per-position tile lookups, so the definition lives in one place).

// Look up the heightmap array-layer slot for the tile containing
// `world_xz`. Returns `SLOT_MAP_UNLOADED` for out-of-grid coordinates
// and for tiles whose slot map entry is unloaded. Callers should
// branch on the unloaded sentinel before issuing any texture sample
// that depends on the slot. Declared here (not in
// `terrain_common.wgsl`) because it references the `tile_slot_map`
// binding — only this shader file and the fragment shader bind it,
// so the shadow / debug shaders stay slot-map-free.
fn lookup_tile_slot(world_xz: vec2<f32>) -> u32 {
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

// Multi-tile heightmap sample: translates world XZ to the right
// tile + UV, looks up the slot in the slot map, and samples the
// heightmap array at (slot, uv). Returns frame.height_min for
// out-of-bounds queries and for tiles not yet loaded (so the
// vertex stays at the bottom of the height range instead of
// reading a stale slot 0). The fragment shader also calls this
// via the central-difference normal helper.
fn sample_height_multitile(world_xz: vec2<f32>) -> f32 {
    let slot = lookup_tile_slot(world_xz);
    if (slot == SLOT_MAP_UNLOADED) {
        return frame.height_min;
    }
    let lookup = lookup_tile(world_xz);
    return sample_height(lookup.tile_uv, slot, heightmap_tex, heightmap_samp, frame);
}

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> VertexOutput {
    let res = ring.base_resolution;
    let cell = vertex_index;
    let cells_per_row = res;
    let gx = cell % cells_per_row;
    let gy = cell / cells_per_row;

    // World-space XZ of this grid vertex.
    let local_xz = vec2<f32>(f32(gx), f32(gy)) * ring.cell_scale;
    let world_xz = ring.world_offset + local_xz;

    // Multi-tile heightmap lookup. Each vertex independently
    // resolves to whichever tile of the terrain grid it sits over,
    // samples that tile's slot in the heightmap array, and uses
    // the within-tile UV for the sample. This is the fix for the
    // "every vertex samples slot 0" bug from the single-tile
    // shader.
    var height = sample_height_multitile(world_xz);

    // T-junction stitching for LOD boundaries. Adjacent rings have
    // cell sizes differing by 2x, so this ring's outer-edge vertices
    // include "T" vertices that hang between two adjacent vertices
    // of the next-coarser ring (which has half the resolution along
    // the same edge). Without snapping, the T vertex sits at a
    // different Y than the linear interpolation between its
    // neighbours, producing a visible seam.
    //
    // The fix: for vertices on the outer edge (any of the four
    // boundary rows / columns), if the grid coord along the edge is
    // odd, snap the height to the average of the two enclosing
    // even-indexed vertices. Interior vertices (the common case
    // for `(res - 2)^2` of the mesh) take the straight sample path.
    let on_left = gx == 0u;
    let on_right = gx == res - 1u;
    let on_bottom = gy == 0u;
    let on_top = gy == res - 1u;
    let step_world = ring.cell_scale;
    if (on_left || on_right) && (gy % 2u == 1u) {
        let h_lo = sample_height_multitile(vec2<f32>(world_xz.x, world_xz.y - step_world));
        let h_hi = sample_height_multitile(vec2<f32>(world_xz.x, world_xz.y + step_world));
        height = (h_lo + h_hi) * 0.5;
    } else if (on_bottom || on_top) && (gx % 2u == 1u) {
        let h_lo = sample_height_multitile(vec2<f32>(world_xz.x - step_world, world_xz.y));
        let h_hi = sample_height_multitile(vec2<f32>(world_xz.x + step_world, world_xz.y));
        height = (h_lo + h_hi) * 0.5;
    }

    // UV passed to the fragment shader is the within-tile UV at
    // this vertex (matches the heightmap sample's UV space). The
    // fragment shader will redo the multi-tile lookup for splatmap
    // and layer textures.
    let primary_lookup = lookup_tile(world_xz);
    let uv = primary_lookup.tile_uv;

    let world_position = vec3<f32>(world_xz.x, height, world_xz.y);
    var out: VertexOutput;
    out.world_position = world_position;
    out.heightmap_uv = uv;
    out.splatmap_uv = uv;
    out.lod_level = f32(ring.lod_level);
    out.clip_position = view.view_projection * vec4<f32>(world_position, 1.0);
    return out;
}
