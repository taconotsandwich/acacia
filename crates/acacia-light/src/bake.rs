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
    pub intensity: f32,
    /// Distance at which the light's contribution reaches zero (`0` = no cutoff).
    pub range: f32,
}

/// A directional light to bake from (uniform, no distance falloff).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct BakeDirectionalLight {
    pub color: [f32; 3],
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
    probes
        .iter()
        .map(|&position| {
            let mut irradiance = ambient;
            for light in directionals {
                for (irradiance_channel, color_channel) in irradiance.iter_mut().zip(light.color) {
                    *irradiance_channel += color_channel * light.intensity;
                }
            }
            for light in points {
                let dist_sq = distance_squared(position, light.position);
                let dist = dist_sq.sqrt();
                // Smooth window in [0, 1]: 1 at the light, 0 at `range`.
                let window = if light.range > 0.0 {
                    let t = (1.0 - (dist / light.range).min(1.0)).max(0.0);
                    t * t
                } else {
                    1.0
                };
                let attenuation = window / (1.0 + dist_sq);
                for (irradiance_channel, color_channel) in irradiance.iter_mut().zip(light.color) {
                    *irradiance_channel += color_channel * light.intensity * attenuation;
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
    fn bakes_one_sample_per_probe() {
        let probes = [[0.0; 3], [1.0, 2.0, 3.0], [-4.0, 0.0, 0.0]];
        let baked = bake_light_probes([0.0; 3], &[], &[], &probes);
        assert_eq!(baked.len(), probes.len());
        for (sample, probe) in baked.iter().zip(probes.iter()) {
            assert_eq!(sample.position, *probe);
        }
    }
}
