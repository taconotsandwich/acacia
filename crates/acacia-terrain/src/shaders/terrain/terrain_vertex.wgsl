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
    let height = sample_height(uv, ring.lod_level, heightmap_tex, heightmap_samp, frame);

    let world_position = vec3<f32>(world_xz.x, height, world_xz.y);
    var out: VertexOutput;
    out.world_position = world_position;
    out.heightmap_uv = uv;
    out.splatmap_uv = uv;
    out.lod_level = f32(ring.lod_level);
    out.clip_position = view.view_projection * vec4<f32>(world_position, 1.0);
    return out;
}
