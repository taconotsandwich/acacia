// Terrain shadow pass — depth-only.
//
// Spec the design notes §11.4. Same vertex transform as the GBuffer
// pass but with no fragment outputs; the raster fills the shadow
// atlas depth buffer.
//
// Slice 5a ships a single-cascade depth pass. Per-cascade viewports
// + the "coarser clipmap for distant shadows" optimisation from
// spec §15 land with slice 10.

struct RingPushConstants {
    world_offset: vec2<f32>,
    cell_scale: f32,
    lod_level: u32,
    heightmap_uv_offset: vec2<f32>,
    heightmap_uv_scale: vec2<f32>,
    base_resolution: u32,
};

struct LightViewUniform {
    view_projection: mat4x4<f32>,
};

@group(0) @binding(0) var<uniform> light_view: LightViewUniform;
@group(1) @binding(0) var<uniform> frame: TerrainFrameUniform;
@group(1) @binding(1) var<uniform> ring: RingPushConstants;
@group(2) @binding(0) var heightmap_tex: texture_2d_array<f32>;
@group(2) @binding(1) var heightmap_samp: sampler;

@vertex
fn vs_shadow(@builtin(vertex_index) vertex_index: u32) -> @builtin(position) vec4<f32> {
    let res = ring.base_resolution;
    let cell = vertex_index;
    let gx = cell % res;
    let gy = cell / res;

    let local_xz = vec2<f32>(f32(gx), f32(gy)) * ring.cell_scale;
    let world_xz = ring.world_offset + local_xz;
    let uv = ring.heightmap_uv_offset + (local_xz / (ring.cell_scale * f32(res))) * ring.heightmap_uv_scale;
    let height = sample_height(uv, ring.lod_level, heightmap_tex, heightmap_samp, frame);
    let world_position = vec3<f32>(world_xz.x, height, world_xz.y);
    return light_view.view_projection * vec4<f32>(world_position, 1.0);
}

// Optional fragment stage. Some backends require an empty fragment
// shader even for depth-only passes; some drop it entirely. The
// pipeline.rs entry-point selector decides.
@fragment
fn fs_shadow() {
    // Intentionally empty — depth-only pass writes only depth.
}
