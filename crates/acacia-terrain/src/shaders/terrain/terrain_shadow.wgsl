// Terrain shadow pass — depth-only, multi-cascade.
//
// Spec the design notes §11.4. Same vertex transform as the GBuffer
// pass but with no fragment outputs; the raster fills the shadow
// atlas depth buffer.
//
// `TerrainShadowFeature` iterates `ShadowState.cascades` and binds a
// fresh per-cascade `cascade_view_proj` uniform at group 0 binding 0
// before each cascade's draws. The shader is identical across
// cascades — only the bind-group contents and the viewport rect
// change. When `ShadowState` is missing or has no cascades the
// feature falls back to a single-pass draw using the camera's
// view-projection so editor / headless paths without a directional
// light still render terrain depth (legacy single-cascade
// behaviour).
//
// The "coarser clipmap for distant shadows" optimisation from spec
// §15 is still deferred — distant cascades reuse the same clipmap
// geometry as the GBuffer pass for now.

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

// Per-cascade light-space view-projection rebuilt per cascade pass.
// The terrain feature creates a small ephemeral uniform buffer +
// bind group for each cascade and rebinds it before the cascade's
// draws. Fallback path (no `ShadowState`) reuses the camera's
// view-projection so this binding is always valid.
@group(0) @binding(0) var<uniform> cascade_view_proj: LightViewUniform;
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
    return cascade_view_proj.view_projection * vec4<f32>(world_position, 1.0);
}

// Optional fragment stage. Some backends require an empty fragment
// shader even for depth-only passes; some drop it entirely. The
// pipeline.rs entry-point selector decides.
@fragment
fn fs_shadow() {
    // Intentionally empty — depth-only pass writes only depth.
}
