// Shared output upscale sampler (`Linear`, `Nearest`, `SharpBilinear`).
//
// `upscale.xy`: destination pixels per source texel along X and Y.
// `upscale.z`: filter selector (`0.0` = linear, `1.0` = nearest, `2.0` = sharp bilinear).
fn sample_upscaled(
    tex: texture_2d<f32>,
    samp: sampler,
    uv: vec2<f32>,
    upscale: vec4<f32>,
) -> vec4<f32> {
    let mode = upscale.z;
    if (mode < 0.5) {
        return textureSampleLevel(tex, samp, uv, 0.0);
    }
    let dims_u = textureDimensions(tex, 0);
    let dims = vec2<f32>(dims_u);
    let max_coord = max(vec2<i32>(dims_u) - vec2<i32>(1), vec2<i32>(0));
    if (mode < 1.5) {
        let coord = clamp(vec2<i32>(floor(uv * dims)), vec2<i32>(0), max_coord);
        return textureLoad(tex, coord, 0);
    }
    let scale = max(upscale.xy, vec2<f32>(1.0));
    let texel = uv * dims;
    let edge = floor(texel + vec2<f32>(0.5));
    let offset = (texel - edge) * scale;
    if (all(upscale.xy >= vec2<f32>(1.0)) && all(abs(offset) >= vec2<f32>(0.499))) {
        let step_dir = select(vec2<f32>(-0.5), vec2<f32>(0.5), offset >= vec2<f32>(0.0));
        let coord = clamp(vec2<i32>(floor(edge + step_dir)), vec2<i32>(0), max_coord);
        return textureLoad(tex, coord, 0);
    }
    let sharp_uv = (edge + clamp(offset, vec2<f32>(-0.5), vec2<f32>(0.5))) / dims;
    return textureSampleLevel(tex, samp, sharp_uv, 0.0);
}
