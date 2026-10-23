// sky/capture_atmosphere.wgsl - The atmosphere's sky captured into the cube
// the scene is lit by: each texel holds the sky's luminance along its
// direction, seen from the world's origin, in scene-referred cd/m^2 (the
// lights carry no pre-exposure; lighting applies it). As in the sky drawn,
// rays that meet the ground stop there, and the lights' discs are left out.

#import "sky_luminance.wgsl"
#import "../common/cube_face.wgsl"

@group(0) @binding(0) var<uniform> atmosphere: Atmosphere;
@group(0) @binding(1) var<uniform> view: SkyView;
@group(0) @binding(2) var transmittance_lut: texture_2d<f32>;
@group(0) @binding(3) var multiscattering_lut: texture_2d<f32>;
@group(0) @binding(4) var lut_sampler: sampler;
// The cube's six faces, one layer each.
@group(0) @binding(5) var capture: texture_storage_2d_array<rgba16float, write>;

@compute @workgroup_size(8, 8, 1)
fn cs_main(@builtin(global_invocation_id) id: vec3<u32>) {
    let size = textureDimensions(capture).x;
    if id.x >= size || id.y >= size || id.z >= 6u {
        return;
    }
    let direction = cube_texel_direction(id.z, id.xy, size);
    let luminance = atmosphere_sky_luminance(
        atmosphere, view, transmittance_lut, multiscattering_lut, lut_sampler, direction);
    textureStore(capture, id.xy, id.z, vec4<f32>(min(luminance, vec3<f32>(HALF_MAX)), 1.0));
}
