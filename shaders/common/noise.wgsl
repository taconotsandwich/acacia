// common/noise.wgsl - Noise and random utilities for screen-space effects

/// Interleaved gradient noise - deterministic, screen-space noise pattern.
/// Produces values in [0, 1) with good spatial distribution.
fn interleaved_gradient_noise(pixel: vec2<f32>) -> f32 {
    let magic = vec3<f32>(0.06711056, 0.00583715, 52.9829189);
    return fract(magic.z * fract(dot(pixel, magic.xy)));
}

/// Generate a 2D rotation angle from pixel position using IGN.
fn noise_rotation_angle(pixel: vec2<f32>) -> f32 {
    return interleaved_gradient_noise(pixel) * 6.28318530718; // TWO_PI
}
