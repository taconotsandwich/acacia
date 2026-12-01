// post/bloom.wgsl - HDR bloom extraction and combine

#import "../fullscreen.wgsl"

struct BloomParams {
    x: f32,
    y: f32,
    z: f32,
    w: f32,
};

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var bloom_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> params: BloomParams;

fn bright_pass(color: vec3<f32>, threshold: f32, knee: f32) -> vec3<f32> {
    // `brightness` is the max HDR channel and may have wide dynamic range, so it
    // stays f32. The soft-knee curve below operates on values bounded by the
    // knee width and the [0,1]-ish contribution ratio, which are precision-safe
    // in half precision; run them in `hf` (identity under the f32 prelude).
    let brightness = max(max(color.r, color.g), color.b);
    let safe_knee = max(hf(knee), hf(0.0001));
    let soft = clamp(hf(brightness) - hf(threshold) + safe_knee, hf(0.0), hf(2.0) * safe_knee);
    let soft_contribution = soft * soft / (hf(4.0) * safe_knee + hf(0.0001));
    let hard_contribution = max(hf(brightness) - hf(threshold), hf(0.0));
    let contribution = max(soft_contribution, hard_contribution) / max(hf(brightness), hf(0.0001));
    return color * f32(contribution);
}

@fragment
fn fs_prefilter(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let hdr = textureSample(source_tex, linear_sampler, in.uv).rgb;
    let bloom = bright_pass(hdr, params.x, params.y);
    return vec4<f32>(bloom, 1.0);
}

@fragment
fn fs_combine(in: FullscreenOutput) -> @location(0) vec4<f32> {
    let hdr = textureSample(source_tex, linear_sampler, in.uv).rgb;
    let bloom = textureSample(bloom_tex, linear_sampler, in.uv).rgb;
    let contribution = bloom * max(params.x, 0.0) * clamp(params.y, 0.0, 1.0);
    return vec4<f32>(hdr + contribution, 1.0);
}
