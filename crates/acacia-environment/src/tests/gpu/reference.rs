//! The CPU twin of the lookup-table shaders. It places each texel and
//! samples each ray the way the shaders do, but integrates every
//! transmittance with the CPU model where the shaders read it from their
//! table, so the comparison also covers the tables' own interpolation.

use std::f32::consts::{PI, TAU};

use glam::Vec3;

use crate::AtmosphereMedium;

const DIRECTIONS_PER_AXIS: u32 = 8;
const STEPS: u32 = 20;
const STEP_OFFSET: f32 = 0.3;

/// The unit parameter texel `index` holds along an axis of `size` texels:
/// the first and last texels hold the ends exactly.
fn lut_unit(index: u32, size: u32) -> f32 {
    index as f32 / (size - 1) as f32
}

/// The share of light that survives from transmittance texel `(x, y)` to
/// the top of the atmosphere.
pub(super) fn transmittance(medium: &AtmosphereMedium, x: u32, y: u32, size: [u32; 2]) -> Vec3 {
    let bottom = medium.bottom_radius;
    let horizon = ((medium.top_radius - bottom) * (medium.top_radius + bottom)).sqrt();
    let rho = horizon * lut_unit(y, size[1]);
    let r = (rho * rho + bottom * bottom).sqrt();
    let d_min = medium.top_radius - r;
    let d_max = rho + horizon;
    let d = d_min + lut_unit(x, size[0]) * (d_max - d_min);
    let mu = if d > 0.0 {
        ((horizon * horizon - rho * rho - d * d) / (2.0 * r * d)).clamp(-1.0, 1.0)
    } else {
        1.0
    };
    medium.transmittance(r, mu, medium.distance_to_top(r, mu))
}

/// What a step of `dt` km through a homogeneous slab adds of `source`.
fn integrate_step(source: Vec3, extinction: Vec3, step_transmittance: Vec3, dt: f32) -> Vec3 {
    let thick = (source - source * step_transmittance) / extinction.max(Vec3::splat(1e-20));
    Vec3::select(
        (extinction * dt).cmplt(Vec3::splat(1e-4)),
        source * dt,
        thick,
    )
}

/// The luminance multiple scattering adds at multi-scattering texel
/// `(x, y)` under a sun of unit illuminance.
pub(super) fn multiscattering(medium: &AtmosphereMedium, x: u32, y: u32, size: [u32; 2]) -> Vec3 {
    let sun_cos = (lut_unit(x, size[0]) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let sun = Vec3::new(0.0, sun_cos, (1.0 - sun_cos * sun_cos).max(0.0).sqrt());
    let thickness = medium.thickness();
    let r = medium.bottom_radius
        + (lut_unit(y, size[1]) * thickness).max(0.01_f32.min(0.5 * thickness));
    let origin = Vec3::new(0.0, r, 0.0);

    let mut luminance = Vec3::ZERO;
    let mut transfer = Vec3::ZERO;
    for i in 0..DIRECTIONS_PER_AXIS {
        for j in 0..DIRECTIONS_PER_AXIS {
            let theta = TAU * (i as f32 + 0.5) / DIRECTIONS_PER_AXIS as f32;
            let cos_phi = 1.0 - 2.0 * (j as f32 + 0.5) / DIRECTIONS_PER_AXIS as f32;
            let sin_phi = (1.0 - cos_phi * cos_phi).max(0.0).sqrt();
            let direction = Vec3::new(theta.cos() * sin_phi, cos_phi, theta.sin() * sin_phi);
            let mu = direction.y;
            let hits_ground = medium.ray_hits_ground(r, mu);
            let ray_length = if hits_ground {
                medium.distance_to_ground(r, mu)
            } else {
                medium.distance_to_top(r, mu)
            };
            let dt = ray_length / STEPS as f32;
            let mut throughput = Vec3::ONE;
            for index in 0..STEPS {
                let t = (index as f32 + STEP_OFFSET) * dt;
                let position = origin + t * direction;
                let height = position.length();
                let sample = medium.sample(medium.altitude_along(r, mu, t));
                let scattering = sample.rayleigh_scattering + sample.mie_scattering;
                let step_transmittance = (-sample.extinction * dt).exp();
                let sun_light = medium.transmittance_to_top(height, sun.dot(position) / height);
                let scattered = sun_light * scattering / (4.0 * PI);
                luminance += throughput
                    * integrate_step(scattered, sample.extinction, step_transmittance, dt);
                transfer += throughput
                    * integrate_step(scattering, sample.extinction, step_transmittance, dt);
                throughput *= step_transmittance;
            }
            if hits_ground {
                let up = (origin + ray_length * direction).normalize();
                let sun_mu = sun.dot(up);
                luminance += throughput
                    * medium.transmittance_to_top(medium.bottom_radius, sun_mu)
                    * sun_mu.clamp(0.0, 1.0)
                    * medium.ground_albedo
                    / PI;
            }
        }
    }
    let directions = (DIRECTIONS_PER_AXIS * DIRECTIONS_PER_AXIS) as f32;
    luminance /= directions;
    transfer /= directions;
    luminance / (Vec3::ONE - transfer).max(Vec3::splat(1e-3))
}
