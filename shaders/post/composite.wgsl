// post/composite.wgsl - Blit LDR result to swapchain surface
#import "../fullscreen.wgsl"
#import "../common/color.wgsl"

@group(0) @binding(0) var ldr_texture: texture_2d<f32>;
@group(0) @binding(1) var ldr_sampler: sampler;

struct CompositeParams {
    // The power each shown colour is raised to: the inverse of the
    // frame's `Graphics` brightness, so 1 shows the frame as drawn.
    exponent: f32,
    _padding0: f32,
    _padding1: vec2<f32>,
};

@group(0) @binding(2) var<uniform> params: CompositeParams;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let sampled = textureSample(ldr_texture, ldr_sampler, in.uv);
    let color = vec4<f32>(pow(max(sampled.rgb, vec3<f32>(0.0)), vec3<f32>(params.exponent)), sampled.a);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return vec4<f32>(linear_to_srgb(color.rgb), color.a);
#else
    return color;
#endif
}
