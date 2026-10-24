#import "../fullscreen.wgsl"

@group(0) @binding(0) var cloud_transport: texture_2d<f32>;
@group(0) @binding(1) var cloud_sampler: sampler;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return textureSampleLevel(cloud_transport, cloud_sampler, in.uv, 0.0);
}
