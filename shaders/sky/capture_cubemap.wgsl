// sky/capture_cubemap.wgsl - A cubemap sky captured into the cube the scene
// is lit by: each texel holds the cubemap along its direction, turned by the
// sky's rotation and scaled by its luminance as the sky drawn is, in
// scene-referred cd/m^2.

#import "rotation.wgsl"
#import "../common/constants.wgsl"
#import "../common/cube_face.wgsl"

struct CubemapCapture {
    rotation_sin: f32,
    rotation_cos: f32,
    // The luminance a face texel of one stands for, in cd/m^2.
    luminance: f32,
    // The source mip whose texels are the capture's size.
    lod: f32,
};

@group(0) @binding(0) var<uniform> params: CubemapCapture;
@group(0) @binding(1) var source: texture_cube<f32>;
@group(0) @binding(2) var source_sampler: sampler;
// The cube's six faces, one layer each.
@group(0) @binding(3) var capture: texture_storage_2d_array<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(capture).x;
    if id.x >= size || id.y >= size || id.z >= 6u {
        return;
    }
    let direction = environment_sample_direction(
        cube_texel_direction(id.z, id.xy, size), params.rotation_sin, params.rotation_cos);
    let color = textureSampleLevel(source, source_sampler, direction, params.lod).rgb;
    let luminance = min(color * params.luminance, vec3<f32>(HALF_MAX));
    textureStore(capture, id.xy, id.z, vec4<f32>(luminance, 1.0));
}

@compute @workgroup_size(8, 8, 1)
fn cs_black(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(capture).x;
    if id.x >= size || id.y >= size || id.z >= 6u { return; }
    textureStore(capture, id.xy, id.z, vec4<f32>(0.0, 0.0, 0.0, 1.0));
}
