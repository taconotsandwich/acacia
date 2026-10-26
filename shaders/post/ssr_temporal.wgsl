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

#import "../common/screen_uv.wgsl"

#import "../common/constants.wgsl"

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

/// Unproject a UV + NDC depth into world space using the supplied inverse
/// view-projection matrix. `uv_to_ndc` here and `ndc_to_uv` in the
/// reprojection are the mapping `reconstruct_view_pos` in ssr.wgsl and
/// the shared Rust temporal math (`reproject_to_prev_uv` /
/// `unproject_to_world`) use too.
fn unproject(inv_vp: mat4x4<f32>, uv: vec2<f32>, depth: f32) -> vec3<f32> {
    let ndc = vec4<f32>(uv_to_ndc(uv), depth, 1.0);
    let world = inv_vp * ndc;
    return world.xyz / world.w;
}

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

    // Sky / background: nothing meaningful to reproject, keep current SSR.
    if depth >= 1.0 || depth <= 0.0 {
        textureStore(output_tex, coord, current_rgba);
        return;
    }

    // Reconstruct the current-frame world position and reproject it into the
    // previous frame to find where this surface point was last frame.
    let world_pos = unproject(params.inv_view_proj, uv, depth);
    let prev_clip = params.prev_view_proj * vec4<f32>(world_pos, 1.0);
    if prev_clip.w <= 0.0 {
        // Behind the previous camera: reject.
        textureStore(output_tex, coord, current_rgba);
        return;
    }
    let prev_ndc = prev_clip.xyz / prev_clip.w;
    let prev_uv = ndc_to_uv(prev_ndc.xy);

    // Off-screen reprojection: no valid history, reject.
    if prev_uv.x < 0.0 || prev_uv.x > 1.0 || prev_uv.y < 0.0 || prev_uv.y > 1.0 {
        textureStore(output_tex, coord, current_rgba);
        return;
    }

    // Disocclusion test: sample the stored previous depth at the reprojected
    // UV, reconstruct the previous world position, and reject history if it
    // disagrees with the current world position beyond a scale-relative
    // tolerance (a different surface now occupies that texel).
    let prev_full = vec2<i32>(prev_uv * vec2<f32>(depth_dims));
    let prev_d = textureLoad(prev_depth_tex, prev_full, 0).r;
    if prev_d >= 1.0 || prev_d <= 0.0 {
        textureStore(output_tex, coord, current_rgba);
        return;
    }
    let prev_world = unproject(params.inv_prev_view_proj, prev_uv, prev_d);
    let disp = length(world_pos - prev_world);
    // Scale-relative tolerance: reject when the reprojected and stored previous
    // world positions differ by more than `depth_reject` of the current point's
    // distance from the camera. EPSILON guards a point exactly at the origin.
    let tolerance = params.depth_reject * max(length(world_pos), EPSILON);
    if disp > tolerance {
        textureStore(output_tex, coord, current_rgba);
        return;
    }

    // Accept: sample history at the reprojected (full-res) texel and blend.
    let hist_dims = textureDimensions(history_tex);
    let hist_coord = vec2<i32>(prev_uv * vec2<f32>(hist_dims));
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
