// Terrain debug visualisation pass.
//
// Spec the design notes §11.5 and §15 Regression Snapshots. Renders
// each LOD ring in a distinct colour band so a pixel-diff against a
// reference image verifies that ring count, position, and ordering
// have not drifted.
//
// This is the shader the Phase Gate "LOD color visualization
// snapshot" test (slice 5c) renders.

struct RingPushConstants {
    world_offset: vec2<f32>,
    cell_scale: f32,
    lod_level: u32,
    heightmap_uv_offset: vec2<f32>,
    heightmap_uv_scale: vec2<f32>,
    base_resolution: u32,
};

struct DebugVertexOutput {
    @builtin(position) clip_position: vec4<f32>,
    @location(0) lod_level: f32,
};

@group(0) @binding(0) var<uniform> view: ViewUniform;
@group(1) @binding(0) var<uniform> frame: TerrainFrameUniform;
@group(1) @binding(1) var<uniform> ring: RingPushConstants;
@group(2) @binding(0) var heightmap_tex: texture_2d_array<f32>;
@group(2) @binding(1) var heightmap_samp: sampler;

@vertex
fn vs_debug(@builtin(vertex_index) vertex_index: u32) -> DebugVertexOutput {
    let res = ring.base_resolution;
    let cell = vertex_index;
    let gx = cell % res;
    let gy = cell / res;

    let local_xz = vec2<f32>(f32(gx), f32(gy)) * ring.cell_scale;
    let world_xz = ring.world_offset + local_xz;
    let uv = ring.heightmap_uv_offset + (local_xz / (ring.cell_scale * f32(res))) * ring.heightmap_uv_scale;
    let height = sample_height(uv, ring.lod_level, heightmap_tex, heightmap_samp, frame);
    let world_position = vec3<f32>(world_xz.x, height, world_xz.y);

    var out: DebugVertexOutput;
    out.clip_position = view.view_projection * vec4<f32>(world_position, 1.0);
    out.lod_level = f32(ring.lod_level);
    return out;
}

// Pick a colour band per LOD level. 6 fixed bands cover the spec
// default of 6 levels; extras wrap modulo 6.
fn lod_colour(level: u32) -> vec3<f32> {
    let bands = array<vec3<f32>, 6>(
        vec3<f32>(0.95, 0.3, 0.3),   // red       — finest
        vec3<f32>(0.95, 0.6, 0.2),   // orange
        vec3<f32>(0.95, 0.95, 0.2),  // yellow
        vec3<f32>(0.3, 0.95, 0.3),   // green
        vec3<f32>(0.2, 0.5, 0.95),   // blue
        vec3<f32>(0.6, 0.3, 0.95),   // purple    — coarsest
    );
    return bands[level % 6u];
}

@fragment
fn fs_debug(in: DebugVertexOutput) -> @location(0) vec4<f32> {
    let colour = lod_colour(u32(in.lod_level + 0.5));
    return vec4<f32>(colour, 1.0);
}
