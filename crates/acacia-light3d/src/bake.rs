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
    // Keep in sync with distance_attenuation in shaders/pbr/shading/direct.wgsl.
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
#[path = "tests/bake/mod.rs"]
mod tests;
