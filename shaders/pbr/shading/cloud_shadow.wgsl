#import "../../light/cloud_shadow_types.wgsl"
#import "../../light/data.wgsl"

@group(1) @binding(13) var cloud_shadow_volume: texture_3d<f32>;
@group(1) @binding(14) var<uniform> cloud_shadow: CloudShadowParameters;

fn cloud_shadow_tap(cell: vec3<i32>) -> vec2<f32> {
    let side = i32(cloud_shadow.tile.w);
    if any(cell < vec3<i32>(0)) || any(cell >= vec3<i32>(side)) {
        return vec2<f32>(0.0);
    }
    return vec2<f32>(
        textureLoad(cloud_shadow_volume, vec3<i32>(cloud_shadow.tile.xyz) + cell, 0).r, 1.0);

}

// Interpolate canonical optical depth within the supported field. Unsupported
// taps keep their original transmission-one weight, never an adjacent tile.
fn cloud_shadow_visibility(light_flags: u32, world_pos: vec3<f32>) -> f32 {
    if cloud_shadow.state.x == 0u || (light_flags & LIGHT_FLAG_CLOUD_SHADOW) == 0u {
        return 1.0;
    }
    let side = cloud_shadow.tile.w;
    let dimensions = textureDimensions(cloud_shadow_volume);
    if side < 2u || side > 128u || any(dimensions != vec3<u32>(cloud_shadow.state.z)) {
        return 1.0;
    }
    if any(cloud_shadow.tile.xyz > dimensions) { return 1.0; }
    if any(cloud_shadow.tile.xyz + vec3<u32>(side) > dimensions) { return 1.0; }
    let sample = (world_pos - cloud_shadow.world_min.xyz) * cloud_shadow.world_scale.xyz
        * f32(side) - 0.5;
    // These ordered comparisons also reject NaN/Infinity before floor or cast.
    if !all(sample >= vec3<f32>(-1.0)) || !all(sample <= vec3<f32>(f32(side))) {
        return 1.0;
    }
    let lower = vec3<i32>(floor(sample));
    let fraction = fract(sample);
    var weighted_depth = 0.0;
    var support = 0.0;
    for (var z = 0u; z < 2u; z++) {
        for (var y = 0u; y < 2u; y++) {
            for (var x = 0u; x < 2u; x++) {
                let weight = select(1.0 - fraction.x, fraction.x, x == 1u)
                    * select(1.0 - fraction.y, fraction.y, y == 1u)
                    * select(1.0 - fraction.z, fraction.z, z == 1u);
                let tap = cloud_shadow_tap(lower + vec3<i32>(i32(x), i32(y), i32(z)));
                weighted_depth += weight * tap.x;
                support += weight * tap.y;
            }
        }
    }
    if support <= 0.0 { return 1.0; }
    let transmission = exp(-weighted_depth / support);
    return clamp((1.0 - support) + support * transmission, 0.0, 1.0);
}
