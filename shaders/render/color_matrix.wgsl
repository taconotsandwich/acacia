// Affine 3x4 color matrix pass over a region, supporting UI premultiplied LDR
// ([0, 1] clamp), HDR straight grading (post-exposure + Rec.709 saturation)
// with optional alpha/luminance masking, and the output stage over a whole
// finished frame.
#import "filter_common.wgsl"
#import "../common/color.wgsl"
#import "../common/upscale.wgsl"

struct ColorMatrixParams {
    source_uv: vec4<f32>,
    target_uv: vec4<f32>,
    mask_uv: vec4<f32>,
    color_r: vec4<f32>,
    color_g: vec4<f32>,
    color_b: vec4<f32>,
    // x: alpha_scale, or the power each color is raised to (output mode),
    // y: post-matrix saturation (HDR mode), or 1 when the frame holds
    // sRGB-encoded color (output mode),
    // z: mask mode (0=none, 1=alpha, 2=luminance),
    // w: alpha/range mode (0=premultiplied clamp [0, 1], 1=HDR straight >= 0,
    // 2=output: the frame's color as the display shows it, alpha kept)
    controls: vec4<f32>,
    // xy: destination pixels per source texel along X and Y,
    // z: upscale filter (0=linear, 1=nearest, 2=sharp bilinear), w: unused
    upscale: vec4<f32>,
};

@group(0) @binding(0) var source_tex: texture_2d<f32>;
@group(0) @binding(1) var mask_tex: texture_2d<f32>;
@group(0) @binding(2) var linear_sampler: sampler;
@group(0) @binding(3) var<uniform> params: ColorMatrixParams;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FilterOutput {
    return filter_quad_vertex(
        vertex_index,
        params.target_uv,
        params.source_uv,
        params.mask_uv,
    );
}

// The output stage: a display shows a frame's color whatever its alpha, so
// the matrix and the power apply to the color as stored, in linear light.
// The store clamps what a normalized frame cannot hold.
fn output_color(texel: vec4<f32>) -> vec4<f32> {
    let encoded = params.controls.y > 0.5;
    let exponent = params.controls.x;
    var color = max(texel.rgb, vec3<f32>(0.0));
    if (encoded) {
        color = srgb_to_linear(color);
    }
    let row_input = vec4<f32>(color, 1.0);
    color = max(
        vec3<f32>(
            dot(params.color_r, row_input),
            dot(params.color_g, row_input),
            dot(params.color_b, row_input),
        ),
        vec3<f32>(0.0),
    );
    if (exponent != 1.0) {
        color = pow(color, vec3<f32>(exponent));
    }
    if (encoded) {
        color = linear_to_srgb(color);
    }
    return vec4<f32>(color, texel.a);
}

@fragment
fn fs_main(in: FilterOutput) -> @location(0) vec4<f32> {
    if (params.controls.w > 1.5) {
        return output_color(textureSampleLevel(source_tex, linear_sampler, in.uv, 0.0));
    }
    let hdr_mode = params.controls.w > 0.5;
    if (!hdr_mode && !filter_in_bounds(in.uv, params.source_uv)) {
        return vec4<f32>(0.0);
    }
    let texel = sample_upscaled(source_tex, linear_sampler, in.uv, params.upscale);
    let mask = filter_mask_coverage(
        mask_tex,
        linear_sampler,
        in.mask_uv,
        params.controls.z,
    );
    if (hdr_mode) {
        let base = max(texel.rgb, vec3<f32>(0.0));
        let row_input = vec4<f32>(base, 1.0);
        var graded = max(
            vec3<f32>(
                dot(params.color_r, row_input),
                dot(params.color_g, row_input),
                dot(params.color_b, row_input),
            ),
            vec3<f32>(0.0),
        );
        let saturation = params.controls.y;
        if (saturation != 1.0) {
            let luminance = dot(graded, vec3<f32>(0.2126, 0.7152, 0.0722));
            graded = max(
                mix(vec3<f32>(luminance), graded, saturation),
                vec3<f32>(0.0),
            );
        }
        return vec4<f32>(graded * mask, texel.a);
    }
    let straight = texel.rgb / max(texel.a, 0.0001);
    let row_input = vec4<f32>(straight, 1.0);
    let transformed = clamp(
        vec3<f32>(
            dot(params.color_r, row_input),
            dot(params.color_g, row_input),
            dot(params.color_b, row_input),
        ),
        vec3<f32>(0.0),
        vec3<f32>(1.0),
    );
    let alpha = clamp(texel.a * mask * params.controls.x, 0.0, 1.0);
    return vec4<f32>(transformed * alpha, alpha);
}
