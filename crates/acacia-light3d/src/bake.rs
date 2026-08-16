//! Offline light-probe baking: estimate per-probe diffuse irradiance from the
//! scene's analytic lights.
//!
//! This is a CPU bake (no GPU) — the lighting counterpart to the navmesh bake.
//! An agent or the editor supplies the lights and a set of probe positions and
//! reads back the irradiance reaching each probe, so authored static lighting
//! can be precomputed without a window or a render device.

/// A point light to bake from, in world space.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakePointLight {
    pub position: [f32; 3],
    pub color: [f32; 3],
    /// Luminous power in lumens.
    pub intensity: f32,
    /// Distance at which the light's contribution reaches zero (`0` = no cutoff).
    pub range: f32,
}

/// A directional light to bake from (uniform, no distance falloff).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeDirectionalLight {
    pub color: [f32; 3],
    /// Illuminance in lux.
    pub intensity: f32,
}

/// A baked probe: its position and the RGB diffuse irradiance reaching it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ProbeSample {
    pub position: [f32; 3],
    pub irradiance: [f32; 3],
}

fn distance_squared(a: [f32; 3], b: [f32; 3]) -> f32 {
    let dx = a[0] - b[0];
    let dy = a[1] - b[1];
    let dz = a[2] - b[2];
    dx * dx + dy * dy + dz * dz
}

const DISTANCE_ATTENUATION_EPSILON: f32 = 1e-6;

fn distance_attenuation(distance: f32, range: f32) -> f32 {
    // Keep in sync with distance_attenuation in shaders/pbr/lighting.wgsl.
    if range <= 0.0 {
        return 1.0;
    }
    let ratio = distance / range;
    let ratio2 = ratio * ratio;
    let ratio4 = ratio2 * ratio2;
    let falloff = (1.0 - ratio4).clamp(0.0, 1.0);
    (falloff * falloff) / (distance * distance).max(DISTANCE_ATTENUATION_EPSILON)
}

/// Bake omnidirectional diffuse irradiance at each probe: a constant `ambient`
/// term, every directional light (uniform, no falloff), and every point light
/// attenuated by inverse-square distance with a smooth range cutoff. The result
/// is deterministic and GPU-free.
pub fn bake_light_probes(
    ambient: [f32; 3],
    directionals: &[BakeDirectionalLight],
    points: &[BakePointLight],
    probes: &[[f32; 3]],
) -> Vec<ProbeSample> {
    let point_intensities = points
        .iter()
        .map(|light| crate::units::luminous_intensity(light.intensity, -1.0))
        .collect::<Vec<_>>();

    probes
        .iter()
        .map(|&position| {
            let mut irradiance = ambient;
            for light in directionals {
                for (irradiance_channel, color_channel) in irradiance.iter_mut().zip(light.color) {
                    *irradiance_channel += color_channel * light.intensity;
                }
            }
            for (light, intensity) in points.iter().zip(point_intensities.iter().copied()) {
                let dist_sq = distance_squared(position, light.position);
                let dist = dist_sq.sqrt();
                let attenuation = distance_attenuation(dist, light.range);
                for (irradiance_channel, color_channel) in irradiance.iter_mut().zip(light.color) {
                    *irradiance_channel += color_channel * intensity * attenuation;
                }
            }
            ProbeSample {
                position,
                irradiance,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn distance_attenuation_matches_shader_formula() {
        let cases = [
            (0.0001_f32, 10.0_f32),
            (5.0, 10.0),
            (9.999, 10.0),
            (10.0, 10.0),
        ];

        for (distance, range) in cases {
            let ratio = distance / range;
            let shader_falloff =
                (1.0 - ratio.powi(4)).clamp(0.0, 1.0).powi(2) / (distance * distance).max(1e-6);
            let rust_falloff = distance_attenuation(distance, range);
            assert!(
                (rust_falloff - shader_falloff).abs() <= 1e-5,
                "distance {distance} with range {range}: Rust {rust_falloff}, shader {shader_falloff}"
            );
        }

        assert_eq!(distance_attenuation(10.0, 10.0), 0.0);
    }

    #[test]
    fn zero_range_has_no_distance_attenuation() {
        assert_eq!(distance_attenuation(5.0, 0.0), 1.0);
    }

    #[test]
    fn distance_attenuation_is_monotonically_decreasing() {
        let range = 10.0;
        let mut previous = distance_attenuation(0.0001, range);

        for step in 1..1_000 {
            let distance = range * step as f32 / 1_000.0;
            let current = distance_attenuation(distance, range);
            assert!(
                current <= previous,
                "falloff increased from {previous} to {current} at distance {distance}"
            );
            previous = current;
        }
    }

    #[test]
    fn point_light_irradiance_falls_off_with_distance() {
        let light = BakePointLight {
            position: [0.0; 3],
            color: [1.0, 1.0, 1.0],
            intensity: 4.0,
            range: 10.0,
        };
        let near = bake_light_probes([0.0; 3], &[], &[light], &[[1.0, 0.0, 0.0]])[0];
        let far = bake_light_probes([0.0; 3], &[], &[light], &[[5.0, 0.0, 0.0]])[0];
        assert!(
            near.irradiance[0] > far.irradiance[0],
            "closer probe must receive more light"
        );
        assert!(far.irradiance[0] >= 0.0);

        // Beyond the range, only the ambient term remains.
        let outside = bake_light_probes([0.1, 0.1, 0.1], &[], &[light], &[[20.0, 0.0, 0.0]])[0];
        assert_eq!(outside.irradiance, [0.1, 0.1, 0.1]);
    }

    #[test]
    fn point_light_converts_luminous_power_before_baking() {
        let power_lm = 800.0_f32;
        let distance = 2.0_f32;
        let range = 10.0_f32;
        let light = BakePointLight {
            position: [0.0; 3],
            color: [1.0; 3],
            intensity: power_lm,
            range,
        };

        let sample = bake_light_probes([0.0; 3], &[], &[light], &[[distance, 0.0, 0.0]])[0];
        let expected_intensity = power_lm / (4.0 * std::f32::consts::PI);
        let distance_ratio = distance / range;
        let expected_falloff = (1.0 - distance_ratio.powi(4)).clamp(0.0, 1.0);
        let expected_attenuation =
            expected_falloff.powi(2) / (distance * distance).max(DISTANCE_ATTENUATION_EPSILON);
        let expected_irradiance = expected_intensity * expected_attenuation;

        assert!((sample.irradiance[0] - expected_irradiance).abs() < 1e-5);
    }

    #[test]
    fn directional_and_ambient_are_distance_independent() {
        let dir = BakeDirectionalLight {
            color: [0.2, 0.4, 0.6],
            intensity: 1.0,
        };
        let near = bake_light_probes([0.05; 3], &[dir], &[], &[[0.0; 3]])[0];
        let far = bake_light_probes([0.05; 3], &[dir], &[], &[[100.0, 0.0, 0.0]])[0];
        assert_eq!(near.irradiance, far.irradiance);
        // ambient.b (0.05) + directional.b (0.6 * 1.0).
        assert!((near.irradiance[2] - 0.65).abs() < 1e-6);
    }

    #[test]
    fn directional_light_preserves_authored_illuminance() {
        let illuminance_lux = 750.0;
        let light = BakeDirectionalLight {
            color: [1.0; 3],
            intensity: illuminance_lux,
        };

        let sample = bake_light_probes([0.0; 3], &[light], &[], &[[3.0, 4.0, 5.0]])[0];

        assert_eq!(sample.irradiance, [illuminance_lux; 3]);
    }

    #[test]
    fn zero_point_light_power_contributes_nothing() {
        let ambient = [0.1, 0.2, 0.3];
        let light = BakePointLight {
            position: [0.0; 3],
            color: [1.0, 0.5, 0.25],
            intensity: 0.0,
            range: 10.0,
        };

        let sample = bake_light_probes(ambient, &[], &[light], &[[2.0, 0.0, 0.0]])[0];

        assert_eq!(sample.irradiance, ambient);
    }

    #[test]
    fn bakes_one_sample_per_probe() {
        let probes = [[0.0; 3], [1.0, 2.0, 3.0], [-4.0, 0.0, 0.0]];
        let baked = bake_light_probes([0.0; 3], &[], &[], &probes);
        assert_eq!(baked.len(), probes.len());
        for (sample, probe) in baked.iter().zip(probes.iter()) {
            assert_eq!(sample.position, *probe);
        }
    }
}
