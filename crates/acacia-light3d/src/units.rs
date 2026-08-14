use std::f32::consts::PI;

/// Luminous intensity in candela from luminous power in lumens, distributed
/// over the solid angle subtended by `cos_outer`. A point light passes -1
/// (full sphere).
pub fn luminous_intensity(power_lm: f32, cos_outer: f32) -> f32 {
    // Keep a zero-width cone from producing a zero solid angle.
    let cos_outer = cos_outer.min(1.0 - f32::EPSILON);
    power_lm / (2.0 * PI * (1.0 - cos_outer))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn point_light_converts_lumens_to_candela() {
        let intensity = luminous_intensity(800.0, -1.0);

        assert!((intensity - 63.66).abs() < 0.01);
    }

    #[test]
    fn spot_light_concentrates_power_within_its_cone() {
        let cos_outer = 30.0_f32.to_radians().cos();
        let intensity = luminous_intensity(800.0, cos_outer);

        assert!((intensity - 950.0).abs() < 1.0);
    }

    #[test]
    fn point_light_uses_full_sphere_solid_angle() {
        assert_eq!(luminous_intensity(800.0, -1.0), 800.0 / (4.0 * PI));
    }

    #[test]
    fn zero_width_cone_is_finite() {
        assert!(luminous_intensity(800.0, 1.0).is_finite());
    }

    #[test]
    fn zero_power_has_zero_intensity() {
        assert_eq!(luminous_intensity(0.0, 0.5), 0.0);
    }
}
