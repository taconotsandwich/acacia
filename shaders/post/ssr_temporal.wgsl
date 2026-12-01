// post/ssr_temporal.wgsl - Temporal accumulation / reprojection for SSR.
//
// For each full-res output texel this pass reprojects the previous frame's
// resolved reflection colour using camera motion, blends it with the current
// frame's reflection, and rejects history on disocclusion (depth/position
// disagreement) or when the reprojected sample falls off-screen or behind the
// previous camera.
//
//   out = mix(current_rgba, history_rgba, history_weight)   on accept
//   out = current_rgba                                       on reject
//
// History/current/output are all Rgba16Float reflection COLOR (vec4), full-res.
// Reflections are view-dependent, so the blend weight is kept modest relative
// to AO; subjective ghosting under motion remains a human-inspection boundary.
//
// Inputs:
//   ssr_tex       (binding 0) - current frame SSR result, full-res rgba
//   depth_tex     (binding 1) - current frame linear/NDC depth, full-res
//   history_tex   (binding 2) - previous frame resolved SSR, full-res rgba
//   prev_depth    (binding 3) - previous frame depth, full-res
//   output_tex    (binding 4) - resolved SSR, full-res rgba (storage)
//   params        (binding 5) - reprojection uniforms

#import "temporal_common.wgsl"

struct SsrTemporalParams {
    // Current frame view*projection (kept for completeness; the resolve uses
    // inv_view_proj to unproject and prev_view_proj to reproject).
    view_proj: mat4x4<f32>,
    // Inverse of the current view*projection: unproject current depth to world.
    inv_view_proj: mat4x4<f32>,
    // Previous frame view*projection: project a world position into the
    // previous frame's clip space to find the history texel.
    prev_view_proj: mat4x4<f32>,
    // Inverse of the previous view*projection: unproject the stored previous
    // depth back to a world position for the disocclusion test.
    inv_prev_view_proj: mat4x4<f32>,
    // Full-resolution viewport size in pixels.
    viewport_size: vec2<f32>,
    // History blend weight in [0, 1).
    history_weight: f32,
    // Disocclusion rejection tolerance, expressed as a fraction of the
    // reprojected point's distance from the camera (scale-relative world
    // units). History is rejected when the reprojected and stored previous
    // world positions disagree by more than this.
    depth_reject: f32,
    exposure_ratio: f32,
};

@group(0) @binding(0) var ssr_tex: texture_2d<f32>;
@group(0) @binding(1) var depth_tex: texture_2d<f32>;
@group(0) @binding(2) var history_tex: texture_2d<f32>;
@group(0) @binding(3) var prev_depth_tex: texture_2d<f32>;
@group(0) @binding(4) var output_tex: texture_storage_2d<rgba16float, write>;
@group(0) @binding(5) var<uniform> params: SsrTemporalParams;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let out_dims = textureDimensions(output_tex);
    if gid.x >= out_dims.x || gid.y >= out_dims.y {
        return;
    }

    let coord = vec2<i32>(gid.xy);
    let current_rgba = textureLoad(ssr_tex, coord, 0);
    if current_rgba.a <= 0.0 {
        textureStore(output_tex, coord, vec4<f32>(0.0));
        return;
    }

    // SSR result and depth are both full-res, so this texel maps 1:1 onto the
    // depth texture.
    let depth_dims = textureDimensions(depth_tex);
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(depth_dims);
    let depth = textureLoad(depth_tex, coord, 0).r;

    let reprojected = temporal_reproject_uv(
        params.inv_view_proj,
        params.prev_view_proj,
        params.inv_prev_view_proj,
        uv,
        depth,
        depth_dims,
        params.depth_reject,
        prev_depth_tex,
    );
    if reprojected.z < 0.5 {
        textureStore(output_tex, coord, current_rgba);
        return;
    }

    // Accept: sample history at the reprojected (full-res) texel and blend.
    let hist_dims = textureDimensions(history_tex);
    let hist_coord = vec2<i32>(reprojected.xy * vec2<f32>(hist_dims));
    let previous_rgba = textureLoad(history_tex, hist_coord, 0);
    if previous_rgba.a <= 0.0 {
        textureStore(output_tex, coord, current_rgba); return;
    }
    let history_rgba = vec4<f32>(clamp(previous_rgba.rgb * params.exposure_ratio,
        vec3<f32>(0.0), vec3<f32>(HALF_MAX)), previous_rgba.a);

    let weight = clamp(params.history_weight, 0.0, 0.999);
    let blended = mix(current_rgba, history_rgba, weight);
    textureStore(output_tex, coord, blended);
}
