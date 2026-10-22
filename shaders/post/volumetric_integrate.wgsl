// post/volumetric_integrate.wgsl - Front-to-back integration of the froxel grid
#import "../common/froxel.wgsl"

struct IntegrateParams {
    froxel: FroxelParams,
    // Scales the integrated light into `hdr`'s pre-exposed units.
    pre_exposure: f32,
};

@group(0) @binding(0) var<uniform> params: IntegrateParams;
@group(0) @binding(1) var<storage, read> froxel_grid: array<vec4<f32>>;
@group(0) @binding(2) var volume: texture_storage_3d<rgba16float, write>;

// One invocation per froxel column. Texel (x, y, z) of the volume holds the
// light the fog scatters toward the eye between the eye and the far edge of
// slice z (rgb, pre-exposed) and the transmittance over that span (a).
@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let grid_size = params.froxel.grid_size;
    if gid.x >= grid_size.x || gid.y >= grid_size.y {
        return;
    }

    // Slices are bounded by view depth; the ray crosses each over a span
    // longer by 1 / cos of its angle to the view axis.
    let uv = (vec2<f32>(gid.xy) + 0.5) / vec2<f32>(grid_size.xy);
    let ray_per_depth = 1.0 / -froxel_view_dir(uv, params.froxel).z;

    var light = vec3<f32>(0.0);
    var transmittance = 1.0;
    var near_edge = 0.0;
    for (var z = 0u; z < grid_size.z; z = z + 1u) {
        let far_edge = froxel_slice_far(z, params.froxel);
        let span = (far_edge - near_edge) * ray_per_depth;
        let cell = froxel_grid[froxel_linear_index(vec3<u32>(gid.xy, z), grid_size)];
        let inscatter = cell.rgb;
        let extinction = cell.a;

        // Beer-Lambert over the slice, and the light scattered inside it as
        // seen through the rest of the slice.
        let slice_transmittance = exp(-extinction * span);
        var scattered = inscatter * span;
        if extinction > 1e-6 {
            scattered = inscatter * (1.0 - slice_transmittance) / extinction;
        }
        light += transmittance * scattered;
        transmittance *= slice_transmittance;
        near_edge = far_edge;

        textureStore(
            volume,
            vec3<u32>(gid.xy, z),
            vec4<f32>(light * params.pre_exposure, transmittance),
        );
    }
}
