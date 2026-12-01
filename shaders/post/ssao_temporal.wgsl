// post/ssao_temporal.wgsl - Temporal accumulation / reprojection for SSAO.
//
// For each half-res output texel this pass reprojects the previous frame's
// resolved AO using camera motion, blends it with the current frame's AO, and
// rejects history on disocclusion (depth/position disagreement) or when the
// reprojected sample falls off-screen.
//
//   out = mix(current_ao, history_ao, history_weight)   on accept
//   out = current_ao                                     on reject
//
// Inputs:
//   ao            (binding 0) - current frame AO, half-res
//   depth_tex     (binding 1) - current frame linear/NDC depth, full-res
//   ao_history    (binding 2) - previous frame resolved AO, half-res
//   prev_depth    (binding 3) - previous frame depth, full-res
//   output_tex    (binding 4) - resolved AO, half-res (storage)
//   params        (binding 5) - reprojection uniforms

#import "temporal_common.wgsl"

struct SsaoTemporalParams {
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
};

@group(0) @binding(0) var ao_tex: texture_2d<f32>;
@group(0) @binding(1) var depth_tex: texture_2d<f32>;
@group(0) @binding(2) var history_tex: texture_2d<f32>;
@group(0) @binding(3) var prev_depth_tex: texture_2d<f32>;
@group(0) @binding(4) var output_tex: texture_storage_2d<r32float, write>;
@group(0) @binding(5) var<uniform> params: SsaoTemporalParams;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let out_dims = textureDimensions(output_tex);
    if gid.x >= out_dims.x || gid.y >= out_dims.y {
        return;
    }

    let coord = vec2<i32>(gid.xy);
    let current_ao = textureLoad(ao_tex, coord, 0).r;

    // Map this half-res texel to the full-res depth coordinate (the SSAO pass
    // dispatches at half-res and samples full-res depth at coord*2).
    let full_coord = coord * 2;
    let depth_dims = textureDimensions(depth_tex);
    let uv = (vec2<f32>(full_coord) + 0.5) / vec2<f32>(depth_dims);
    let depth = textureLoad(depth_tex, full_coord, 0).r;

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
        textureStore(output_tex, coord, vec4<f32>(current_ao, 0.0, 0.0, 0.0));
        return;
    }

    // Accept: sample history at the reprojected half-res texel and blend.
    let hist_dims = textureDimensions(history_tex);
    let hist_coord = vec2<i32>(reprojected.xy * vec2<f32>(hist_dims));
    let history_ao = textureLoad(history_tex, hist_coord, 0).r;

    let weight = clamp(params.history_weight, 0.0, 0.999);
    let blended = mix(current_ao, history_ao, weight);
    textureStore(output_tex, coord, vec4<f32>(blended, 0.0, 0.0, 0.0));
}
