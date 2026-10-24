use acacia_light3d::ProbeVolumeSample;
use glam::Vec3;

use super::lightmap_raster::SurfaceTexel;

pub(super) fn denoise(
    size: [u32; 2],
    surface: &[Option<SurfaceTexel>],
    samples: &mut [ProbeVolumeSample],
) {
    let [width, height] = size.map(|n| n as usize);
    assert_eq!(surface.len(), width * height);
    assert_eq!(samples.len(), surface.len());
    // Keep the original irradiance guide so repeated passes retain light edges.
    let guides = samples.to_vec();
    for _ in 0..2 {
        let input = samples.to_vec();
        for y in 0..height {
            for x in 0..width {
                let index = y * width + x;
                let Some(center) = surface[index] else {
                    continue;
                };
                let mut weight = 0.0;
                let mut l0 = Vec3::ZERO;
                let mut l1 = [Vec3::ZERO; 3];
                let center_light = luminance(guides[index].l0);
                for ny in y.saturating_sub(1)..=(y + 1).min(height - 1) {
                    for nx in x.saturating_sub(1)..=(x + 1).min(width - 1) {
                        let at = ny * width + nx;
                        let Some(other) = surface[at] else {
                            continue;
                        };
                        let normal = center.normal.dot(other.normal).max(0.0).powi(32);
                        let du = nx as f32 - x as f32;
                        let dv = ny as f32 - y as f32;
                        // Use the raster footprint, never a possibly unrelated chart neighbor.
                        let footprint = (center.world_step[0] * du + center.world_step[1] * dv)
                            .length_squared();
                        let distance = if at == index {
                            0.0
                        } else if footprint > 0.0 && footprint.is_finite() {
                            center.position.distance_squared(other.position) / footprint
                                * (du * du + dv * dv)
                        } else {
                            continue;
                        };
                        let light = luminance(guides[at].l0);
                        let sigma = 0.25 * center_light.max(light).max(0.1);
                        let radiance = (-0.5 * ((light - center_light) / sigma).powi(2)).exp();
                        let share = normal * (-0.5 * distance).exp() * radiance;
                        weight += share;
                        l0 += input[at].l0 * share;
                        for (out, value) in l1.iter_mut().zip(input[at].l1) {
                            *out += value * share;
                        }
                    }
                }
                samples[index].l0 = l0 / weight;
                samples[index].l1 = l1.map(|value| value / weight);
            }
        }
    }
}

fn luminance(value: Vec3) -> f32 {
    value.max(Vec3::ZERO).dot(Vec3::new(0.2126, 0.7152, 0.0722))
}

#[cfg(test)]
#[path = "../tests/scene_bake/lightmap_denoise.rs"]
mod tests;
