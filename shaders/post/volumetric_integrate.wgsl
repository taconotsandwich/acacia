// post/volumetric_integrate.wgsl - Front-to-back ray march through froxel grid
#import "../common/froxel.wgsl"

struct IntegrateParams {
    froxel: FroxelParams,
};

@group(0) @binding(0) var<uniform> params: IntegrateParams;
@group(0) @binding(1) var<storage, read> froxel_grid: array<vec4<f32>>;
@group(0) @binding(2) var output_tex: texture_storage_2d<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) gid: vec3<u32>) {
    let dims = textureDimensions(output_tex);
    if gid.x >= dims.x || gid.y >= dims.y {
        return;
    }

    let grid_size = params.froxel.grid_size;

    // Map pixel to grid XY
    let grid_x = u32(f32(gid.x) / f32(dims.x) * f32(grid_size.x));
    let grid_y = u32(f32(gid.y) / f32(dims.y) * f32(grid_size.y));

    // Integrate front-to-back through depth slices
    var accumulated_color = vec3<f32>(0.0);
    var transmittance = 1.0;

    let depth_step = 1.0 / f32(grid_size.z);

    for (var z = 0u; z < grid_size.z; z = z + 1u) {
        let coord = vec3<u32>(min(grid_x, grid_size.x - 1u), min(grid_y, grid_size.y - 1u), z);
        let idx = froxel_linear_index(coord, grid_size);
        let cell = froxel_grid[idx];

        let inscatter = cell.rgb;
        let extinction = cell.a;

        // Beer-Lambert transmittance for this slice
        let slice_transmittance = exp(-extinction * depth_step);

        // Accumulate
        accumulated_color += transmittance * inscatter * depth_step;
        transmittance *= slice_transmittance;

        // Early exit if fully opaque
        if transmittance < 0.001 {
            break;
        }
    }

    textureStore(output_tex, vec2<i32>(gid.xy), vec4<f32>(accumulated_color, 1.0 - transmittance));
}
