// post/composite.wgsl - Blit LDR result to swapchain surface
#import "../fullscreen.wgsl"
#import "../common/color.wgsl"
#import "../common/upscale.wgsl"

struct CompositeParams {
    source_uv: vec4<f32>,
    // xy: destination pixels per source texel along X and Y,
    // z: upscale filter (0=linear, 1=nearest, 2=sharp bilinear), w: unused
    upscale: vec4<f32>,
};

@group(0) @binding(0) var ldr_texture: texture_2d<f32>;
@group(0) @binding(1) var ldr_sampler: sampler;
@group(0) @binding(2) var<uniform> params: CompositeParams;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let uv = mix(params.source_uv.xy, params.source_uv.zw, in.uv);
    let color = sample_upscaled(ldr_texture, ldr_sampler, uv, params.upscale);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return vec4<f32>(linear_to_srgb(color.rgb), color.a);
#else
    return color;
#endif
}
