//! The CPU twin of the lookup-table shaders. It places each texel and
//! samples each ray the way the shaders do, but integrates every
//! transmittance with the CPU model where the shaders read it from their
//! table, so the comparison also covers the tables' own interpolation.

use acacia_core::engine::ToGlam;
use std::f32::consts::{PI, TAU};

use glam::{Vec2, Vec3};

use crate::AtmosphereMedium;
use crate::atmosphere::{mie_phase, rayleigh_phase};
use crate::atmosphere_luts::GpuSkyView;

const DIRECTIONS_PER_AXIS: u32 = 8;
const STEPS: u32 = 20;
const SKY_VIEW_STEPS: u32 = 30;
const STEP_OFFSET: f32 = 0.3;
const HALF_MAX: f32 = 65504.0;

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
    medium.transmittance(r, mu, medium.distance_to_top(r, mu)).to_glam()
}

/// What a step of `dt` km through a homogeneous slab adds of `source`.
fn integrate_step(source: Vec3, extinction: Vec3, step_transmittance: Vec3, dt: f32) -> Vec3 {
    let thick = (source - source * step_transmittance) / extinction.max(Vec3::splat(1e-20));
    Vec3::select((extinction * dt).cmplt(Vec3::splat(1e-4)), source * dt, thick)
}

/// The luminance multiple scattering adds at multi-scattering texel
/// `(x, y)` under a sun of unit illuminance.
pub(super) fn multiscattering(medium: &AtmosphereMedium, x: u32, y: u32, size: [u32; 2]) -> Vec3 {
    let sun_cos = (lut_unit(x, size[0]) * 2.0 - 1.0).clamp(-1.0, 1.0);
    let sun = Vec3::new(0.0, sun_cos, (1.0 - sun_cos * sun_cos).max(0.0).sqrt());
    let thickness = medium.thickness();
    let r = medium.bottom_radius + (lut_unit(y, size[1]) * thickness).max(0.01_f32.min(0.5 * thickness));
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
                let step_transmittance = (-sample.extinction * dt).to_glam().exp();
                let sun_light = medium.transmittance_to_top(height, sun.dot(position) / height);
                let scattered = sun_light * scattering / (4.0 * PI);
                luminance += throughput
                    * integrate_step(scattered.to_glam(), sample.extinction.to_glam(), step_transmittance, dt);
                transfer += throughput
                    * integrate_step(
                        scattering.to_glam(),
                        sample.extinction.to_glam(),
                        step_transmittance,
                        dt,
                    );
                throughput *= step_transmittance;
            }
            if hits_ground {
                let up = (origin + ray_length * direction).normalize();
                let sun_mu = sun.dot(up);
                luminance += throughput
                    * medium.transmittance_to_top(medium.bottom_radius, sun_mu).to_glam()
                    * sun_mu.clamp(0.0, 1.0)
                    * medium.ground_albedo.to_glam()
                    / PI;
            }
        }
    }
    let directions = (DIRECTIONS_PER_AXIS * DIRECTIONS_PER_AXIS) as f32;
    luminance /= directions;
    transfer /= directions;
    luminance / (Vec3::ONE - transfer).max(Vec3::splat(1e-3))
}

/// The value a filtered read of `table`, `size` texels, gives at unit
/// parameter `unit`, whose ends are the first and last texels' centres.
fn sample_table(table: &[Vec3], size: [u32; 2], unit: Vec2) -> Vec3 {
    let last = Vec2::new((size[0] - 1) as f32, (size[1] - 1) as f32);
    let position = unit.clamp(Vec2::ZERO, Vec2::ONE) * last;
    let low = position.floor().min(last - 1.0).max(Vec2::ZERO);
    let weight = position - low;
    let texel = |x: f32, y: f32| table[(y as u32 * size[0] + x as u32) as usize];
    let top = texel(low.x, low.y).lerp(texel(low.x + 1.0, low.y), weight.x);
    let bottom = texel(low.x, low.y + 1.0).lerp(texel(low.x + 1.0, low.y + 1.0), weight.x);
    top.lerp(bottom, weight.y)
}

/// The direction sky-view texel `(x, y)` of a table `size` texels holds
/// from radius `r`, with y the view's zenith.
fn sky_view_direction(medium: &AtmosphereMedium, r: f32, x: u32, y: u32, size: [u32; 2]) -> Vec3 {
    let longitude = TAU * (x as f32 + 0.5) / size[0] as f32;
    let v = y as f32 / (size[1] - 1) as f32;
    let bottom = medium.bottom_radius;
    let ground = (((r - bottom) * (r + bottom)).max(0.0).sqrt() / r).acos();
    let horizon = PI - ground;
    let zenith = if v < 0.5 {
        let coord = 1.0 - 2.0 * v;
        horizon * (1.0 - coord * coord)
    } else {
        let coord = 2.0 * v - 1.0;
        horizon + ground * coord * coord
    };
    Vec3::new(
        zenith.sin() * longitude.cos(),
        zenith.cos(),
        zenith.sin() * longitude.sin(),
    )
}

/// The sky's luminance at sky-view texel `(x, y)` for `view`.
pub(super) fn sky_view(
    medium: &AtmosphereMedium,
    view: &GpuSkyView,
    multiscattering: &[Vec3],
    multiscattering_size: [u32; 2],
    x: u32,
    y: u32,
    size: [u32; 2],
) -> Vec3 {
    let direction = sky_view_direction(medium, view.radius, x, y, size);
    sky_luminance(medium, view, multiscattering, multiscattering_size, direction)
}

/// The sky's luminance along `direction` for `view`, capped as half floats
/// store it, reading multiple scattering from the GPU's multi-scattering
/// table, which the tables' own test holds to the CPU model.
pub(super) fn sky_luminance(
    medium: &AtmosphereMedium,
    view: &GpuSkyView,
    multiscattering: &[Vec3],
    multiscattering_size: [u32; 2],
    direction: Vec3,
) -> Vec3 {
    segment(
        medium,
        view,
        multiscattering,
        multiscattering_size,
        direction,
        f32::INFINITY,
    )
    .0
}

/// Finite-distance transport through the same medium as the visible sky.
pub(super) fn segment(
    medium: &AtmosphereMedium,
    view: &GpuSkyView,
    multiscattering: &[Vec3],
    multiscattering_size: [u32; 2],
    direction: Vec3,
    max_distance: f32,
) -> (Vec3, Vec3) {
    let r = view.radius;
    let mu = direction.y;
    let ray_length = if medium.ray_hits_ground(r, mu) {
        medium.distance_to_ground(r, mu)
    } else {
        medium.distance_to_top(r, mu)
    };
    let ray_length = ray_length.min(max_distance.max(0.0));
    let origin = Vec3::new(0.0, r, 0.0);
    let thickness = medium.thickness();

    let mut luminance = Vec3::ZERO;
    let mut throughput = Vec3::ONE;
    for index in 0..SKY_VIEW_STEPS {
        let start = index as f32 / SKY_VIEW_STEPS as f32;
        let end = (index + 1) as f32 / SKY_VIEW_STEPS as f32;
        let dt = ray_length * (end * end - start * start);
        let t = ray_length * start * start + STEP_OFFSET * dt;
        let position = origin + t * direction;
        let height = position.length();
        let up = position / height;
        let sample = medium.sample(medium.altitude_along(r, mu, t));
        let scattering = sample.rayleigh_scattering + sample.mie_scattering;
        let step_transmittance = (-sample.extinction * dt).to_glam().exp();
        let mut source = Vec3::ZERO;
        for light in &view.lights {
            let towards = light.direction();
            let cos_theta = direction.dot(towards);
            let light_mu = towards.dot(up);
            let direct = medium.transmittance_to_top(height, light_mu);
            let unit = Vec2::new(light_mu * 0.5 + 0.5, (height - medium.bottom_radius) / thickness);
            let multiple = sample_table(multiscattering, multiscattering_size, unit);
            let single = direct
                * (sample.rayleigh_scattering * rayleigh_phase(cos_theta)
                    + sample.mie_scattering * mie_phase(cos_theta, medium.mie_anisotropy));
            source += light.illuminance() * (single.to_glam() + multiple * scattering.to_glam());
        }
        luminance += throughput * integrate_step(source, sample.extinction.to_glam(), step_transmittance, dt);
        throughput *= step_transmittance;
    }
    (luminance.min(Vec3::splat(HALF_MAX)), throughput)
}
