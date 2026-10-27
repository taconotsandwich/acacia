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
// 4. Inside a thin transition band near the ring's outer boundary,
//    blends the height sample toward the next-coarser ring's
//    resolution (spec §5 "LOD Transition Blending") so vertices do
//    not pop discontinuously as the camera moves between LOD levels.
// 5. Outputs clip position + interpolators for the fragment stage.

struct RingPushConstants {
    world_offset: vec2<f32>,
    cell_scale: f32,
    lod_level: u32,
    heightmap_uv_offset: vec2<f32>,
    heightmap_uv_scale: vec2<f32>,
    base_resolution: u32,
    // 1u when this is the outermost (coarsest) clipmap ring — the
    // LOD transition blend skips for it because there is no
    // next-coarser ring to mix toward. 0u otherwise. Spec §5 "LOD
    // Transition Blending".
    is_outermost: u32,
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
    // World-space normal sampled from the precomputed normal map at
    // group 2 binding 9 when `frame.use_precomputed_normals == 1u`.
    // Flat interpolation per spec §11 — the fragment uses the
    // provoking vertex's normal for the whole triangle, matching
    // authored per-vertex normals exactly without re-blending across
    // the triangle interior. When the flag is off, the vertex stage
    // emits `vec3<f32>(0.0, 1.0, 0.0)` and the fragment ignores this
    // varying in favour of its central-difference gradient.
    @location(4) @interpolate(flat) precomputed_normal: vec3<f32>,
};

#ifdef TERRAIN_FORWARD
#define TERRAIN_VIEW_PROJECTION camera.view_proj
#define TERRAIN_CAMERA_XZ camera.camera_position.xz
#else
#define TERRAIN_VIEW_PROJECTION view.view_projection
#define TERRAIN_CAMERA_XZ view.camera_world.xz
@group(0) @binding(0) var<uniform> view: ViewUniform;
#endif
@group(TERRAIN_FRAME_GROUP) @binding(0) var<uniform> frame: TerrainFrameUniform;
@group(TERRAIN_FRAME_GROUP) @binding(1) var<uniform> ring: RingPushConstants;
@group(TERRAIN_TEXTURE_GROUP) @binding(0) var heightmap_tex: texture_2d_array<f32>;
@group(TERRAIN_TEXTURE_GROUP) @binding(1) var heightmap_samp: sampler;
@group(TERRAIN_TEXTURE_GROUP) @binding(7) var<storage, read> tile_slot_map: array<u32>;
// Precomputed normal map — per-tile world-space normals encoded in
// RGB (decoded `(rgb * 2.0 - 1.0)`). One array layer per resident
// tile slot, indexed by the same `tile_slot_map` as the heightmap.
// Sampled only when `frame.use_precomputed_normals == 1u`; the render
// pass binds the dedicated normal texture populated by tile uploads.
// Spec §5 / §11 `TERRAIN_PRECOMPUTED_NORMALS`.
@group(TERRAIN_TEXTURE_GROUP) @binding(9) var terrain_normal_tex: texture_2d_array<f32>;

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

// Bilinear height sample on the coarser ring's vertex grid (spacing
// = 2 * current ring spacing). The coarser ring only has vertices at
// integer multiples of `coarser_spacing`; this function reconstructs
// what its triangle interpolator would emit at `world_xz` by snapping
// to the enclosing coarser-grid cell, sampling height at all four
// corners via `sample_height_multitile`, and bilinearly interpolating
// by the fractional position within the cell. The bilinear pass is
// the "single bilinear blend" called out in spec §5 "LOD Transition
// Blending" — without it the coarser sample would stair-step in
// coarser_spacing increments instead of producing a smooth height
// the smoothstep blend can lerp into.
fn sample_height_coarser_blend(world_xz: vec2<f32>, coarser_spacing: f32) -> f32 {
    let scaled = world_xz / coarser_spacing;
    let base = floor(scaled);
    let frac = scaled - base;
    let p00 = base * coarser_spacing;
    let p10 = p00 + vec2<f32>(coarser_spacing, 0.0);
    let p01 = p00 + vec2<f32>(0.0, coarser_spacing);
    let p11 = p00 + vec2<f32>(coarser_spacing, coarser_spacing);
    let h00 = sample_height_multitile(p00);
    let h10 = sample_height_multitile(p10);
    let h01 = sample_height_multitile(p01);
    let h11 = sample_height_multitile(p11);
    let h0 = mix(h00, h10, frac.x);
    let h1 = mix(h01, h11, frac.x);
    return mix(h0, h1, frac.y);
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

    // LOD transition blend (spec §5 "LOD Transition Blending").
    //
    // Without this pass, vertices near a ring's outer boundary "pop"
    // in Y as the camera moves: the current ring samples at its own
    // texel density, the next-coarser ring samples at half that
    // density, and the two surfaces meet abruptly at the boundary.
    // The fix blends the height in a thin band near the outer
    // boundary so this ring's surface morphs smoothly into the
    // coarser ring's surface across the band.
    //
    // Math:
    //   ring_extent  = base_resolution * cell_scale     (full edge)
    //   ring_outer   = ring_extent * 0.5                (half-extent
    //                                                    from camera-
    //                                                    centred ring)
    //   dist         = max(|dx|, |dz|)                  (Chebyshev /
    //                                                    L-inf distance:
    //                                                    matches the
    //                                                    square ring
    //                                                    boundary)
    //   band_inner   = ring_outer * (1 - transition_width)
    //   blend_factor = smoothstep(band_inner, ring_outer, dist)
    //                                                   (0 inside,
    //                                                    1 at boundary)
    //   coarser_h    = sample_height_coarser_blend(world_xz,
    //                                              2 * cell_scale)
    //   height       = mix(height, coarser_h, blend_factor)
    //
    // The outermost ring has no coarser ring to mix toward, so the
    // CPU sets `ring.is_outermost = 1u` and the blend is skipped.
    if (ring.is_outermost == 0u) {
        let ring_extent = f32(ring.base_resolution) * ring.cell_scale;
        let ring_outer = ring_extent * 0.5;
        let delta = world_xz - TERRAIN_CAMERA_XZ;
        let dist = max(abs(delta.x), abs(delta.y));
        let band_inner = ring_outer * (1.0 - frame.lod_transition_width);
        let blend_factor = smoothstep(band_inner, ring_outer, dist);
        if (blend_factor > 0.0) {
            let coarser_spacing = ring.cell_scale * 2.0;
            let coarser_h = sample_height_coarser_blend(world_xz, coarser_spacing);
            height = mix(height, coarser_h, blend_factor);
        }
    }

    // UV passed to the fragment shader is the within-tile UV at
    // this vertex (matches the heightmap sample's UV space). The
    // fragment shader will redo the multi-tile lookup for splatmap
    // and layer textures.
    let primary_lookup = lookup_tile(world_xz);
    let uv = primary_lookup.tile_uv;

    // Precomputed-normal sample (spec §11 `TERRAIN_PRECOMPUTED_NORMALS`).
    //
    // When the runtime flag is set, sample the per-tile normal map at
    // this vertex's tile-UV and decode the RGB texel back into a
    // world-space normal `(rgb * 2.0 - 1.0)`. The fragment uses this
    // varying directly instead of running the central-difference
    // gradient — gives smoother per-vertex normals than the gradient
    // can recover, at the cost of one extra texture sample per vertex.
    // When the flag is off, emit `+Y` as a placeholder; the fragment
    // ignores the varying and falls back to its per-fragment central
    // difference. Unloaded slots also fall back to `+Y` so a partial
    // load frame does not leak a stale sampled normal from slot 0.
    var precomputed_normal: vec3<f32> = vec3<f32>(0.0, 1.0, 0.0);
    if (frame.use_precomputed_normals == 1u) {
        let normal_slot = lookup_tile_slot(world_xz);
        if (normal_slot != SLOT_MAP_UNLOADED) {
            let normal_uv = primary_lookup.tile_uv;
            let encoded = textureSampleLevel(
                terrain_normal_tex, heightmap_samp, normal_uv, i32(normal_slot), 0.0,
            ).rgb;
            precomputed_normal = normalize(encoded * 2.0 - vec3<f32>(1.0));
        }
    }

    let world_position = vec3<f32>(world_xz.x, height, world_xz.y);
    var out: VertexOutput;
    out.world_position = world_position;
    out.heightmap_uv = uv;
    out.splatmap_uv = uv;
    out.lod_level = f32(ring.lod_level);
    out.precomputed_normal = precomputed_normal;
    out.clip_position = TERRAIN_VIEW_PROJECTION * vec4<f32>(world_position, 1.0);
    return out;
}
