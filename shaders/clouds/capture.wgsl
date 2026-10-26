#import "march.wgsl"
#import "../common/cube_face.wgsl"

@group(0) @binding(0) var clear_sky: texture_2d_array<f32>;
@group(0) @binding(2) var sky_sampler: sampler;
@group(0) @binding(1) var capture: texture_storage_2d_array<rgba16float, write>;

@compute @workgroup_size(8, 8)
fn cs_main(@builtin(global_invocation_id) cell: vec3<u32>) {
    let size = textureDimensions(capture).x;
    if cell.x >= size || cell.y >= size || cell.z >= 6u { return; }
    let direction = cube_texel_direction(cell.z, cell.xy, size);
    let transport = cloud_march(vec3<f32>(0.0), direction, clouds.optics.z).transport;
    let uv = (vec2<f32>(cell.xy) + 0.5) / f32(size);
    let sky = textureSampleLevel(clear_sky, sky_sampler, uv, i32(cell.z), 0.0).rgb;
    let radiance = min(transport.rgb + transport.a * sky, vec3<f32>(HALF_MAX));
    textureStore(capture, cell.xy, cell.z, vec4<f32>(radiance, 1.0));
}
