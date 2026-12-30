// common/math.wgsl - Math utilities
#import "constants.wgsl"

fn saturate(x: f32) -> f32 {
    return clamp(x, 0.0, 1.0);
}

fn saturate3(v: vec3<f32>) -> vec3<f32> {
    return clamp(v, vec3<f32>(0.0), vec3<f32>(1.0));
}

fn remap(value: f32, from_low: f32, from_high: f32, to_low: f32, to_high: f32) -> f32 {
    return to_low + (value - from_low) * (to_high - to_low) / (from_high - from_low);
}

fn light_range_window(distance: f32, range: f32) -> f32 {
    if (range <= 0.0) {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let falloff = saturate(1.0 - ratio2 * ratio2);
    return falloff * falloff;
}

fn light_attenuation(distance: f32, range: f32) -> f32 {
    if (range <= 0.0) {
        return 1.0;
    }
    return light_range_window(distance, range) / max(distance * distance, EPSILON);
}
