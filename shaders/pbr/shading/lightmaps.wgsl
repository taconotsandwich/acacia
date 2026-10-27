#import "lookup.wgsl"

struct LightmapSample {
    irradiance: vec3<f32>,
    valid: bool,
};

fn lightmap_coefficient(origin: vec2<i32>, size: vec2<i32>, atlas_size: vec2<i32>, layer: i32, uv: vec2<f32>) -> vec4<f32> {
    // The existing lookup sampler is linear/clamp. Clamp to this rectangle's
    // texel centres, so bilinear taps never reach a neighbouring lightmap.
    let pixel = clamp(uv * vec2<f32>(size) - 0.5, vec2<f32>(0.0), vec2<f32>(size - vec2<i32>(1)));
    let coordinate = (vec2<f32>(origin) + pixel + 0.5) / vec2<f32>(atlas_size);
    return textureSampleLevel(lighting_lookup, lighting_lookup_sampler, coordinate, layer, 0.0);
}

fn sample_baked_lightmap(index: u32, uv: vec2<f32>, normal: vec3<f32>) -> LightmapSample {
    if index == 0u || index > probe_volumes.lightmap_count
        || any(uv != uv) || any(abs(uv) > vec2<f32>(1.0)) || any(uv < vec2<f32>(0.0)) {
        return LightmapSample(vec3<f32>(0.0), false);
    }
    let offset = probe_volumes.lightmap_offset + (index - 1u) * 4u;
    if offset + 3u >= arrayLength(&probe_volumes.payload) {
        return LightmapSample(vec3<f32>(0.0), false);
    }
    let origin = vec2<i32>(probe_volumes.payload[offset]);
    let size = vec2<i32>(probe_volumes.payload[offset + 1u]);
    let layer_width = probe_volumes.payload[offset + 2u];
    let height_layers = probe_volumes.payload[offset + 3u];
    let layer = i32(layer_width.x);
    let dimensions = vec2<i32>(i32(layer_width.y), i32(height_layers.x));
    if any(size <= vec2<i32>(0)) || any(origin < vec2<i32>(0))
        || any(dimensions <= vec2<i32>(0))
        || any(origin + size > dimensions)
        || layer < 0 || layer + 3 >= i32(height_layers.y) {
        return LightmapSample(vec3<f32>(0.0), false);
    }
    let l0 = lightmap_coefficient(origin, size, dimensions, layer, uv);
    if l0.a <= 0.0 {
        return LightmapSample(vec3<f32>(0.0), false);
    }
    let irradiance = (l0.rgb
        + lightmap_coefficient(origin, size, dimensions, layer + 1, uv).rgb * normal.x
        + lightmap_coefficient(origin, size, dimensions, layer + 2, uv).rgb * normal.y
        + lightmap_coefficient(origin, size, dimensions, layer + 3, uv).rgb * normal.z) / l0.a;
    return LightmapSample(max(irradiance, vec3<f32>(0.0)), true);
}
