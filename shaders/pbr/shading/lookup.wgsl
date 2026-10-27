struct IblParams {
    mip_max: f32,
    enabled: u32,
    lookup_inverse: vec2<f32>,
};
@group(1) @binding(10) var<uniform> ibl_params: IblParams;

// One array and sampler serve the split-sum BRDF and both LTC blocks.
@group(1) @binding(18) var lighting_lookup: texture_2d_array<f32>;
@group(1) @binding(19) var lighting_lookup_sampler: sampler;

const LIGHTING_LOOKUP_SIZE: f32 = 256.0;
const LTC_SIZE: f32 = 64.0;

fn lighting_brdf(uv: vec2<f32>) -> vec2<f32> {
    let pixel = clamp(uv * LIGHTING_LOOKUP_SIZE, vec2<f32>(0.5), vec2<f32>(LIGHTING_LOOKUP_SIZE - 0.5));
    return textureSampleLevel(lighting_lookup, lighting_lookup_sampler, pixel * ibl_params.lookup_inverse, 0, 0.0).rg;
}

// Preserve the original 64-square table's clamping and half-texel phase.
// The light loop is non-uniform, so each read names its mip explicitly.
fn ltc_texel(uv: vec2<f32>, layer: i32) -> vec4<f32> {
    let source_uv = clamp(uv, vec2<f32>(0.0), vec2<f32>(1.0));
    let centred = source_uv * ((LTC_SIZE - 1.0) / LTC_SIZE) + 0.5 / LTC_SIZE;
    return textureSampleLevel(
        lighting_lookup, lighting_lookup_sampler,
        centred * LTC_SIZE * ibl_params.lookup_inverse, layer + 1, 0.0,
    );
}
