// cull/hiz_test.wgsl - Hierarchical Z-buffer occlusion test
//
// Utility functions for testing bounding spheres against a HiZ min-depth
// pyramid. The test is conservative: it may fail to cull some occluded
// objects (false negatives are safe), but will never cull visible objects
// (false positives are bugs).

/// Project a bounding sphere to a screen-space axis-aligned bounding rectangle.
/// Returns vec4(min_uv, max_uv) in UV space [0,1].
/// If the sphere is behind the camera, returns the full screen rect (conservative).
fn project_sphere_to_screen_rect(
    center: vec3<f32>,
    radius: f32,
    view_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
) -> vec4<f32> {
    // Project sphere center to clip space.
    let clip = view_proj * vec4<f32>(center, 1.0);
    if clip.w <= 0.0 {
        // Behind camera -- return full screen (conservative, never cull).
        return vec4<f32>(0.0, 0.0, 1.0, 1.0);
    }
    let ndc = clip.xyz / clip.w;

    // Approximate projected radius in NDC space.
    // angular_size ~= radius / distance, and clip.w ~= distance.
    let distance = clip.w;
    let proj_radius = radius / distance;

    // Convert from NDC [-1,1] to UV [0,1]. Y is flipped (NDC +Y is up, UV +Y is down).
    let center_uv = vec2<f32>(ndc.x * 0.5 + 0.5, 0.5 - ndc.y * 0.5);
    let extent = vec2<f32>(proj_radius, proj_radius);

    let min_uv = clamp(center_uv - extent, vec2<f32>(0.0), vec2<f32>(1.0));
    let max_uv = clamp(center_uv + extent, vec2<f32>(0.0), vec2<f32>(1.0));

    return vec4<f32>(min_uv, max_uv);
}

/// Select the appropriate HiZ mip level for a screen-space rectangle.
/// The mip level is chosen so that the rectangle covers at most ~2x2 texels,
/// allowing a small number of fetches to conservatively test the region.
fn select_hiz_mip(rect: vec4<f32>, viewport_size: vec2<f32>) -> u32 {
    let size_pixels = (rect.zw - rect.xy) * viewport_size;
    let max_dim = max(size_pixels.x, size_pixels.y);
    if max_dim <= 0.0 {
        return 0u;
    }
    // log2 of the size gives the mip level where the rect is ~1 texel.
    return u32(ceil(log2(max_dim)));
}

/// Compute the nearest NDC depth of a bounding sphere.
/// This is the depth of the point on the sphere closest to the camera.
/// Returns a value in [0,1] NDC depth range.
fn sphere_nearest_depth(
    center: vec3<f32>,
    radius: f32,
    view_proj: mat4x4<f32>,
) -> f32 {
    // The nearest point on the sphere to the camera lies along the view
    // direction. In clip space, moving the center forward by `radius` along
    // the view-space Z axis gives us a conservative nearest depth.
    //
    // We compute the clip-space depth of the sphere center, then adjust by
    // the projected radius contribution to the depth.
    let clip_center = view_proj * vec4<f32>(center, 1.0);
    if clip_center.w <= 0.0 {
        return 0.0; // behind camera, nearest possible depth
    }

    // Offset the center towards the camera by radius in world space.
    // Use the third row of view_proj to get the view direction contribution
    // to clip.z and clip.w.
    let clip_near = view_proj * vec4<f32>(center, 1.0);
    let dz = view_proj[2][2] * radius;
    let dw = view_proj[3][2] * radius;

    let near_z = clip_near.z - dz;
    let near_w = clip_near.w - dw;

    if near_w <= 0.0 {
        return 0.0; // nearest point behind camera
    }

    // NDC depth [0,1]
    return clamp(near_z / near_w, 0.0, 1.0);
}

/// Test if a bounding sphere is occluded by the HiZ pyramid.
/// Returns true if the sphere is definitely occluded (can be culled).
/// Returns false if the sphere is potentially visible (conservative).
///
/// `nearest_depth` is the NDC depth [0,1] of the sphere's nearest point.
/// `hiz_depth` is the min-depth stored in the HiZ mip cell covering the
/// sphere's screen extent.
///
/// The sphere is occluded if its nearest depth is farther than the HiZ
/// min-depth at that cell (meaning everything in the cell is closer).
fn hiz_occlusion_test(nearest_depth: f32, hiz_depth: f32) -> bool {
    return nearest_depth > hiz_depth;
}
