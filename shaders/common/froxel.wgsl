// common/froxel.wgsl - Frustum-aligned voxel (froxel) coordinate math
//
// Froxel and screen UVs start at the top-left corner with y pointing down;
// depth slice z spans view depths [froxel_slice_far(z - 1), froxel_slice_far(z)]
// and slice 0 starts at the eye.
#import "screen_uv.wgsl"

struct FroxelParams {
    grid_size: vec3<u32>,  // x, y, z grid dimensions
    near: f32,
    far: f32,
    inv_proj: mat4x4<f32>,
    viewport_size: vec2<f32>,
    _padding: vec2<f32>,
};

/// View-space unit direction of the ray through a screen UV.
fn froxel_view_dir(uv: vec2<f32>, params: FroxelParams) -> vec3<f32> {
    let ndc_xy = uv_to_ndc(uv);
    let view_pos = params.inv_proj * vec4<f32>(ndc_xy, 0.5, 1.0);
    return normalize(view_pos.xyz / view_pos.w);
}

/// View depth of the far edge of depth slice `z`, spaced exponentially from
/// `near` to `far` for near-field precision.
fn froxel_slice_far(z: u32, params: FroxelParams) -> f32 {
    let t = f32(z + 1u) / f32(params.grid_size.z);
    return params.near * pow(params.far / params.near, t);
}

/// Convert a froxel grid coordinate to the view-space position at the center of the froxel cell.
fn froxel_to_world(froxel: vec3<u32>, params: FroxelParams) -> vec3<f32> {
    let uv = (vec2<f32>(froxel.xy) + 0.5) / vec2<f32>(params.grid_size.xy);
    let depth_slice = (f32(froxel.z) + 0.5) / f32(params.grid_size.z);

    // Exponential depth distribution for better near-field precision
    let linear_depth = params.near * pow(params.far / params.near, depth_slice);

    let view_dir = froxel_view_dir(uv, params);
    return view_dir * linear_depth / (-view_dir.z);
}

/// Convert a screen UV and view-space Z to the froxel grid index.
fn world_to_froxel(screen_uv: vec2<f32>, view_z: f32, params: FroxelParams) -> vec3<u32> {
    // Screen-space XY
    let grid_xy = vec2<u32>(screen_uv * vec2<f32>(params.grid_size.xy));

    // Exponential depth slicing
    let t = log((-view_z) / params.near) / log(params.far / params.near);
    let grid_z = u32(clamp(t * f32(params.grid_size.z), 0.0, f32(params.grid_size.z - 1u)));

    return vec3<u32>(grid_xy, grid_z);
}

/// Compute the linear index into the flat froxel buffer.
fn froxel_linear_index(coord: vec3<u32>, grid_size: vec3<u32>) -> u32 {
    return coord.z * grid_size.x * grid_size.y + coord.y * grid_size.x + coord.x;
}


// Integrated fog texels lie at each logarithmic slice's far edge.
fn sample_fog(volume: texture_3d<f32>, volume_sampler: sampler, uv: vec2<f32>,
    view_depth: f32, near: f32, far: f32) -> vec4<f32> {
    let slices = f32(textureDimensions(volume).z);
    let first_edge = near * pow(far / near, 1.0 / slices);
    let first = textureSampleLevel(volume, volume_sampler, vec3<f32>(uv, 0.5 / slices), 0.0);
    if view_depth < first_edge {
        return mix(vec4<f32>(0.0, 0.0, 0.0, 1.0), first, max(view_depth, 0.0) / first_edge);
    }
    let slice = log(view_depth / near) / log(far / near) * slices;
    return textureSampleLevel(volume, volume_sampler, vec3<f32>(uv, clamp((slice - 0.5) / slices, 0.0, 1.0)), 0.0);
}
