// cull/hiz_test.wgsl - Hierarchical Z-buffer occlusion test
//
// Utility functions for testing bounding spheres against a HiZ max-depth
// pyramid. The test is conservative: it may fail to cull some occluded
// objects (false negatives are safe), but will never cull visible objects
// (false positives are bugs).

fn clip_row(view_proj: mat4x4<f32>, row: u32) -> vec3<f32> {
    return vec3<f32>(
        view_proj[0][row],
        view_proj[1][row],
        view_proj[2][row],
    );
}

/// Project a bounding sphere to a screen-space axis-aligned bounding rectangle.
/// Returns vec4(min_uv, max_uv) in UV space [0,1].
/// If the sphere reaches or crosses the camera plane, returns the full screen rect.
fn project_sphere_to_screen_rect(
    center: vec3<f32>,
    radius: f32,
    view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
) -> vec4<f32> {
    let row0 = clip_row(view_proj, 0u);
    let row1 = clip_row(view_proj, 1u);
    let row3 = clip_row(view_proj, 3u);

    let clip = view_proj * vec4<f32>(center, 1.0);
    let min_w = clip.w - radius * length(row3);
    if min_w <= 0.0 {
        return vec4<f32>(0.0, 0.0, 1.0, 1.0);
    }

    let ndc = clip.xyz / clip.w;
    let half_ndc_x = radius * length(row0 - ndc.x * row3) / min_w;
    let half_ndc_y = radius * length(row1 - ndc.y * row3) / min_w;

    // Convert from NDC [-1,1] to UV [0,1]. Y is flipped (NDC +Y is up, UV +Y is down).
    let center_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let extent_uv = vec2<f32>(half_ndc_x * 0.5, half_ndc_y * 0.5);

    let min_uv = clamp(center_uv - extent_uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let max_uv = clamp(center_uv + extent_uv, vec2<f32>(0.0), vec2<f32>(1.0));

    return vec4<f32>(min_uv, max_uv);
}

/// Select the appropriate HiZ mip level for a screen-space rectangle.
/// The mip level is chosen so that the rectangle spans at most one texel along
/// its longest axis, keeping a 2x2 corner fetch conservative.
fn select_hiz_mip(rect: vec4<f32>, viewport_size: vec2<f32>) -> u32 {
    let size_pixels = (rect.zw - rect.xy) * viewport_size;
    let max_dim = max(size_pixels.x, size_pixels.y);
    if max_dim <= 1.0 {
        return 0u;
    }
    return u32(max(ceil(log2(max_dim)), 0.0));
}

/// Compute the nearest NDC depth of a bounding sphere in [0, 1].
fn sphere_nearest_depth(
    center: vec3<f32>,
    radius: f32,
    view_proj: mat4x4<f32>,
) -> f32 {
    let row2 = clip_row(view_proj, 2u);
    let row3 = clip_row(view_proj, 3u);

    let clip = view_proj * vec4<f32>(center, 1.0);
    let min_w = clip.w - radius * length(row3);
    if min_w <= 0.0 {
        return 0.0;
    }

    let ndc_z = clip.z / clip.w;
    let max_dz = radius * length(row2 - ndc_z * row3) / min_w;
    return clamp(ndc_z - max_dz, 0.0, 1.0);
}

/// Test if a bounding sphere is occluded by the HiZ max-depth pyramid.
/// Returns true if every covered depth texel is closer than `nearest_depth`.
fn hiz_occlusion_test(nearest_depth: f32, hiz_depth: f32) -> bool {
    return nearest_depth > hiz_depth;
}
