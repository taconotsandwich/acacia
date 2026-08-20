use std::f32::consts::PI;

/// Luminous intensity in candela from luminous power in lumens, distributed
/// over the solid angle subtended by `cos_outer`. A point light passes -1
/// (full sphere).
pub fn luminous_intensity(power_lm: f32, cos_outer: f32) -> f32 {
    // Keep a zero-width cone from producing a zero solid angle.
    let cos_outer = cos_outer.min(1.0 - f32::EPSILON);
    power_lm / (2.0 * PI * (1.0 - cos_outer))
}

/// Luminous power in lumens from luminous intensity in candela, distributed
/// over the solid angle subtended by `cos_outer`. A point light passes -1
/// (full sphere).
pub fn luminous_power(intensity_cd: f32, cos_outer: f32) -> f32 {
    // Keep a zero-width cone from producing a zero solid angle.
    let cos_outer = cos_outer.min(1.0 - f32::EPSILON);
    intensity_cd * 2.0 * PI * (1.0 - cos_outer)
}

#[cfg(test)]
#[path = "tests/units/mod.rs"]
mod tests;
