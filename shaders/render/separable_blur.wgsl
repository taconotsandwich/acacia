// Separable 1D Gaussian blur over a region, with optional border clamp/zero and mask.
#import "filter_common.wgsl"

struct SeparableBlurParams {
    source_uv: vec4<f32>,
    target_uv: vec4<f32>,
    mask_uv: vec4<f32>,
    // xy: texel stride along axis, z: adjusted sigma, w: tap count per side
    blur: vec4<f32>,
    // x: zero outside source_uv (>0.5) vs clamp (<=0.5), y: mask mode,
    // z: force opaque alpha = 1.0 (>0.5, HDR bloom) vs blur alpha (<=0.5)
    flags: vec4<f32>,
};

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var mask_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> params: SeparableBlurParams;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FilterOutput {
    return filter_quad_vertex(
        vertex_index,
        params.target_uv,
        params.source_uv,
        params.mask_uv,
    );
}

fn sample_blur_tap(uv: vec2<f32>, zero_border: bool) -> vec4<f32> {
    if (zero_border) {
        if (!filter_in_bounds(uv, params.source_uv)) {
            return vec4<f32>(0.0);
        }
        return textureSampleLevel(source_tex, linear_sampler, uv, 0.0);
    }
    let clamped = clamp(uv, params.source_uv.xy, params.source_uv.zw);
    return textureSampleLevel(source_tex, linear_sampler, clamped, 0.0);
}

@fragment
fn fs_main(in: FilterOutput) -> @location(0) vec4<f32> {
    let zero_border = params.flags.x > 0.5;
    if (zero_border && !filter_in_bounds(in.uv, params.source_uv)) {
        return vec4<f32>(0.0);
    }
    let stride = params.blur.xy;
    let deviation = max(params.blur.z, 0.0001);
    let taps = max(i32(params.blur.w), 0);
    let inv_two_sigma_sq = -0.5 / (deviation * deviation);

    var color = sample_blur_tap(in.uv, zero_border);
    var weights = 1.0;
    for (var step = 1; step <= taps; step += 1) {
        let delta = stride * f32(step);
        let weight = exp(f32(step * step) * inv_two_sigma_sq);
        let pair = sample_blur_tap(in.uv + delta, zero_border)
            + sample_blur_tap(in.uv - delta, zero_border);
        color += pair * weight;
        weights += 2.0 * weight;
    }
    var result = color / max(weights, 0.0001);
    if (params.flags.y >= 0.5) {
        let mask = filter_mask_coverage(
            mask_tex,
            linear_sampler,
            in.mask_uv,
            params.flags.y,
        );
        result *= mask;
    }
    if (params.flags.z > 0.5) {
        return vec4<f32>(result.rgb, 1.0);
    }
    return result;
}
