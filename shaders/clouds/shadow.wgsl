#import "march.wgsl"
#import "../light/cloud_shadow_types.wgsl"

struct CloudShadowGrid {
    view: CloudShadowParameters,
    sun: vec4<f32>,
};
@group(0) @binding(0) var<uniform> cloud_grid: CloudShadowGrid;
@group(0) @binding(1) var shadow_output: texture_storage_3d<r32float, write>;

@compute @workgroup_size(4, 4, 4)
fn cs_main(@builtin(global_invocation_id) cell: vec3<u32>) {
    let side = cloud_grid.view.tile.w;
    if any(cell >= vec3<u32>(side)) { return; }
    let position = cloud_grid.view.world_min.xyz
        + (vec3<f32>(cell) + 0.5) / (cloud_grid.view.world_scale.xyz * f32(side));
    // Saturate only at R32's finite representable maximum. Any larger
    // canonical depth already has exactly zero transmission in f32.
    let optical_depth = min(cloud_light_optical_depth(position, cloud_grid.sun.xyz), FLT_MAX);
    textureStore(shadow_output, vec3<i32>(cloud_grid.view.tile.xyz + cell),
        vec4<f32>(optical_depth, 0.0, 0.0, 1.0));
}
