// Blurred coverage drop-shadow composite over a region, with optional mask.
#import "filter_common.wgsl"

struct ShadowParams {
    source_uv: vec4<f32>,
    target_uv: vec4<f32>,
    mask_uv: vec4<f32>,
    // Premultiplied shadow tint (rgb * a, a).
    color: vec4<f32>,
    // xy: offset in source UV space, z: mask mode (0=none, 1=alpha, 2=luminance),
    // w: 0 = composite beneath above_tex, >0.5 = output shadow only
    controls: vec4<f32>,
};

@group(0) @binding(0) var above_tex: texture_2d<f32>;
@group(0) @binding(1) var shadow_tex: texture_2d<f32>;
@group(0) @binding(2) var mask_tex: texture_2d<f32>;
@group(0) @binding(3) var linear_sampler: sampler;
@group(0) @binding(4) var<uniform> params: ShadowParams;

@vertex
fn vs_main(@builtin(vertex_index) vertex_index: u32) -> FilterOutput {
    return filter_quad_vertex(
        vertex_index,
        params.target_uv,
        params.source_uv,
        params.mask_uv,
    );
}

@fragment
fn fs_main(in: FilterOutput) -> @location(0) vec4<f32> {
    if (!filter_in_bounds(in.uv, params.source_uv)) {
        return vec4<f32>(0.0);
    }
    let at = in.uv - params.controls.xy;
    var cover = 0.0;
    if (filter_in_bounds(at, params.source_uv)) {
        cover = textureSampleLevel(shadow_tex, linear_sampler, at, 0.0).a;
    }
    let shadow = params.color * cover;
    var result = shadow;
    if (params.controls.w < 0.5) {
        let above = textureSampleLevel(above_tex, linear_sampler, in.uv, 0.0);
        result = above + shadow * (1.0 - above.a);
    }
    if (params.controls.z >= 0.5) {
        let mask = filter_mask_coverage(
            mask_tex,
            linear_sampler,
            in.mask_uv,
            params.controls.z,
        );
        result *= mask;
    }
    return result;
}
