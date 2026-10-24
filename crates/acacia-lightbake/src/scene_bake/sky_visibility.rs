use std::f32::consts::PI;

use glam::Vec3;

use crate::integrator::fibonacci_direction;
use crate::{Ray, ShL1, TraceBackend};

/// Project visibility onto the same folded L1 basis as baked irradiance.
/// No radiance, light source or material enters this geometry-only bake.
pub(super) fn bake<B: TraceBackend + ?Sized>(
    backend: &B,
    positions: &[Vec3],
    samples: u32,
) -> Vec<[f32; 4]> {
    let samples = samples.max(64) as usize;
    let directions: Vec<Vec3> = (0..samples)
        .map(|index| fibonacci_direction(index, samples, 0.0))
        .collect();
    let mut rays = Vec::with_capacity(samples);
    let mut occluded = vec![false; samples];
    positions
        .iter()
        .map(|&origin| {
            rays.clear();
            rays.extend(directions.iter().map(|&direction| Ray {
                origin,
                direction,
                t_max: f32::INFINITY,
            }));
            backend.occluded(&rays, &mut occluded);
            if occluded.iter().all(|&blocked| !blocked) {
                return [1.0, 0.0, 0.0, 0.0];
            }
            let mut sh = ShL1::default();
            for (&direction, &blocked) in directions.iter().zip(&occluded) {
                if !blocked {
                    sh.add_sample(direction, Vec3::ONE, 4.0 * PI / samples as f32);
                }
            }
            let sample = super::probe_sample(&sh, 1.0);
            [sample.l0.x, sample.l1[0].x, sample.l1[1].x, sample.l1[2].x]
        })
        .collect()
}

#[cfg(test)]
#[path = "../tests/scene_bake/sky_visibility.rs"]
mod tests;
