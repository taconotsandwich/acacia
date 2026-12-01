// post/anti_aliasing.wgsl - Fullscreen FXAA-style LDR filter

#import "../fullscreen.wgsl"

struct AntiAliasingParams {
    texel_size: vec2<f32>,
    quality: f32,
    sharpness: f32,
};

@group(0) @binding(0) var ldr_texture: texture_2d<f32>;
@group(0) @binding(1) var ldr_sampler: sampler;
@group(0) @binding(2) var<uniform> params: AntiAliasingParams;

fn luma(color: vec3<f32>) -> f32 {
    return dot(color, vec3<f32>(0.299, 0.587, 0.114));
}

@fragment
fn fs_fxaa(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let center = textureSample(ldr_texture, ldr_sampler, in.uv);
    let north = textureSample(ldr_texture, ldr_sampler, in.uv + vec2<f32>(0.0, -params.texel_size.y)).rgb;
    let south = textureSample(ldr_texture, ldr_sampler, in.uv + vec2<f32>(0.0, params.texel_size.y)).rgb;
    let west = textureSample(ldr_texture, ldr_sampler, in.uv + vec2<f32>(-params.texel_size.x, 0.0)).rgb;
    let east = textureSample(ldr_texture, ldr_sampler, in.uv + vec2<f32>(params.texel_size.x, 0.0)).rgb;

    let center_luma = luma(center.rgb);
    let min_luma = min(center_luma, min(min(luma(north), luma(south)), min(luma(west), luma(east))));
    let max_luma = max(center_luma, max(max(luma(north), luma(south)), max(luma(west), luma(east))));
    let contrast = max_luma - min_luma;

    let quality = clamp(params.quality, 1.0, 5.0);
    let blend = clamp(contrast * quality * 4.0, 0.0, 0.85);
    let neighborhood = (north + south + west + east) * 0.25;
    let filtered = mix(center.rgb, neighborhood, blend);
    let sharpened = filtered + (filtered - neighborhood) * clamp(params.sharpness, 0.0, 1.0);

    return vec4<f32>(clamp(sharpened, vec3<f32>(0.0), vec3<f32>(1.0)), center.a);
}

@fragment
fn fs_copy(in: FullscreenOutput) -> @location(0) vec4<f32> {
    return textureSample(ldr_texture, ldr_sampler, in.uv);
}
