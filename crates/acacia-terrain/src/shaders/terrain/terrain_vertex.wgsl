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
    @location(3) lod_level: f32,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> frame: TerrainFrameUniform;
@group(1) @binding(1) var<uniform> ring: RingPushConstants;
@group(2) @binding(0) var heightmap_tex: texture_2d_array<f32>;
@group(2) @binding(1) var heightmap_samp: sampler;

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

    // Heightmap UV: project this vertex's world position into the
    // ring's heightmap-array slot.
    let uv = ring.heightmap_uv_offset + (local_xz / (ring.cell_scale * f32(res))) * ring.heightmap_uv_scale;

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
    // even-indexed vertices. This collapses each pair of inner-ring
    // outer-edge vertices onto the next-coarser ring's vertex
    // positions, eliminating the gap.
    //
    // Interior vertices (the common case for `(res - 2)^2` of the
    // mesh) take the straight sample path.
    var height = sample_height(uv, ring.lod_level, heightmap_tex, heightmap_samp, frame);
    let on_left = gx == 0u;
    let on_right = gx == res - 1u;
    let on_bottom = gy == 0u;
    let on_top = gy == res - 1u;
    if (on_left || on_right) && (gy % 2u == 1u) {
        // Vertical edge, odd y -> average of (gx, y-1) and (gx, y+1).
        let texel_step = ring.heightmap_uv_scale.y / f32(res - 1u);
        let uv_lo = vec2<f32>(uv.x, uv.y - texel_step);
        let uv_hi = vec2<f32>(uv.x, uv.y + texel_step);
        let h_lo = sample_height(uv_lo, ring.lod_level, heightmap_tex, heightmap_samp, frame);
        let h_hi = sample_height(uv_hi, ring.lod_level, heightmap_tex, heightmap_samp, frame);
        height = (h_lo + h_hi) * 0.5;
    } else if (on_bottom || on_top) && (gx % 2u == 1u) {
        // Horizontal edge, odd x -> average of (x-1, gy) and (x+1, gy).
        let texel_step = ring.heightmap_uv_scale.x / f32(res - 1u);
        let uv_lo = vec2<f32>(uv.x - texel_step, uv.y);
        let uv_hi = vec2<f32>(uv.x + texel_step, uv.y);
        let h_lo = sample_height(uv_lo, ring.lod_level, heightmap_tex, heightmap_samp, frame);
        let h_hi = sample_height(uv_hi, ring.lod_level, heightmap_tex, heightmap_samp, frame);
        height = (h_lo + h_hi) * 0.5;
    }

    let world_position = vec3<f32>(world_xz.x, height, world_xz.y);
    var out: VertexOutput;
    out.world_position = world_position;
    out.heightmap_uv = uv;
    out.splatmap_uv = uv;
    out.lod_level = f32(ring.lod_level);
    out.clip_position = view.view_projection * vec4<f32>(world_position, 1.0);
    return out;
}
