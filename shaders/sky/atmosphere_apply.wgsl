#import "../fullscreen.wgsl"
#import "../public/render/camera.wgsl"
#import "../common/screen_uv.wgsl"
#import "../common/aerial.wgsl"

@group(0) @binding(0) var<uniform> camera: AcaciaCameraUniforms;
@group(0) @binding(1) var scene_depth: texture_depth_2d;
@group(0) @binding(2) var luminance: texture_3d<f32>;
@group(0) @binding(3) var transmission: texture_3d<f32>;
@group(0) @binding(4) var volume_sampler: sampler;

fn transport(in: FullscreenOutput) -> AerialTransport {
    let size = vec2<f32>(textureDimensions(scene_depth));
    let pixel = vec2<i32>(clamp(in.uv * size, vec2<f32>(0.0), size - 1.0));
    let depth = textureLoad(scene_depth, pixel, 0);
    if depth >= 1.0 { discard; }
    let world_h = camera.inv_view_proj * vec4<f32>(uv_to_ndc(in.uv), depth, 1.0);
    let view = camera.view * vec4<f32>(world_h.xyz / world_h.w, 1.0);
    return sample_aerial(luminance, transmission, volume_sampler, in.uv, -view.z, camera.far);
}

// Two draws implement spectral transmission without sampling the colour
// attachment: multiply destination RGB, then add already pre-exposed light.
@fragment
fn fs_transmittance(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(transport(in).transmittance, 1.0);
}

@fragment
fn fs_luminance(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return vec4<f32>(transport(in).luminance, 0.0);
}
