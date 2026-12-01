// post/temporal_common.wgsl - Shared temporal reprojection and disocclusion test for SSAO/SSR
#import "../common/screen_uv.wgsl"
#import "../common/constants.wgsl"

fn temporal_reproject_uv(
    inv_view_proj: mat4x4<f32>,
    prev_view_proj: mat4x4<f32>,
    inv_prev_view_proj: mat4x4<f32>,
    uv: vec2<f32>,
    depth: f32,
    depth_dims: vec2<u32>,
    depth_reject: f32,
    prev_depth_tex: texture_2d<f32>,
) -> vec3<f32> {
    if depth >= 1.0 || depth <= 0.0 {
        return vec3<f32>(0.0);
    }

    let world_pos = unproject_pos(inv_view_proj, uv, depth);
    let prev_clip = prev_view_proj * vec4<f32>(world_pos, 1.0);
    if prev_clip.w <= 0.0 {
        return vec3<f32>(0.0);
    }
    let prev_ndc = prev_clip.xyz / prev_clip.w;
    let prev_uv = ndc_to_uv(prev_ndc.xy);

    if prev_uv.x < 0.0 || prev_uv.x > 1.0 || prev_uv.y < 0.0 || prev_uv.y > 1.0 {
        return vec3<f32>(0.0);
    }

    let prev_full = vec2<i32>(prev_uv * vec2<f32>(depth_dims));
    let prev_d = textureLoad(prev_depth_tex, prev_full, 0).r;
    if prev_d >= 1.0 || prev_d <= 0.0 {
        return vec3<f32>(0.0);
    }
    let prev_world = unproject_pos(inv_prev_view_proj, prev_uv, prev_d);
    let disp = length(world_pos - prev_world);
    let tolerance = depth_reject * max(length(world_pos), EPSILON);
    if disp > tolerance {
        return vec3<f32>(0.0);
    }

    return vec3<f32>(prev_uv, 1.0);
}
