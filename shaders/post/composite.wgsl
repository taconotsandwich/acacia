// post/composite.wgsl - Blit LDR result to swapchain surface
#import "../fullscreen.wgsl"
#import "../common/color.wgsl"

@group(0) @binding(0) var ldr_texture: texture_2d<f32>;
@group(0) @binding(1) var ldr_sampler: sampler;

@fragment
fn fs_main(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let color = textureSample(ldr_texture, ldr_sampler, in.uv);
#ifdef TARGET_NEEDS_SRGB_ENCODE
    return vec4<f32>(linear_to_srgb(color.rgb), color.a);
#else
    return color;
#endif
}
