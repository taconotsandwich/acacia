// Shared vertex quad and mask helpers for region-scoped filter passes.

const FILTER_MASK_NONE: f32 = 0.0;
const FILTER_MASK_ALPHA: f32 = 1.0;
const FILTER_MASK_LUMINANCE: f32 = 2.0;

struct FilterOutput {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) mask_uv: vec2<f32>,
};

fn filter_quad_vertex(
    vertex_index: u32,
    target_uv: vec4<f32>,
    source_uv: vec4<f32>,
    mask_uv: vec4<f32>,
) -> FilterOutput {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(0.0, 0.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(0.0, 1.0),
        vec2<f32>(1.0, 0.0),
        vec2<f32>(1.0, 1.0),
    );
    let corner = quad[vertex_index];
    let pos_uv = mix(target_uv.xy, target_uv.zw, corner);
    var out: FilterOutput;
    out.position = vec4<f32>(pos_uv.x * 2.0 - 1.0, 1.0 - pos_uv.y * 2.0, 0.0, 1.0);
    out.uv = mix(source_uv.xy, source_uv.zw, corner);
    out.mask_uv = mix(mask_uv.xy, mask_uv.zw, corner);
    return out;
}

fn filter_in_bounds(uv: vec2<f32>, bounds: vec4<f32>) -> bool {
    return all(uv >= bounds.xy) && all(uv <= bounds.zw);
}

fn filter_mask_coverage(
    mask_tex: texture_2d<f32>,
    mask_sampler: sampler,
    uv: vec2<f32>,
    mode: f32,
) -> f32 {
    if (mode < 0.5) {
        return 1.0;
    }
    let mask = textureSampleLevel(mask_tex, mask_sampler, uv, 0.0);
    if (mode >= FILTER_MASK_LUMINANCE) {
        return dot(mask.rgb, vec3<f32>(0.2126, 0.7152, 0.0722)) * mask.a;
    }
    return mask.a;
}
