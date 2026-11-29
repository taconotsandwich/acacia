//! The light a round source reflects off a PBR surface, integrated in f64
//! over the cone of directions the source fills: what the GPU's sized
//! specular highlights are checked against.
//!
//! The shading model is the one `shaders/pbr/shading/punctual.wgsl` follows
//! for each direction: isotropic GGX specular with Schlick-Smith masking,
//! k = (roughness + 1)^2 / 8, and Schlick Fresnel at the half vector from
//! F0 to 1, over Lambert diffuse weighted by one minus that Fresnel and by
//! one minus the metallic. A Lambertian sphere and the sun both fill their
//! cone with one radiance.

use std::f64::consts::PI;

use glam::DVec3;

use super::reference::Surface;

/// Samples along the cone's polar angle, and as many around it.
const SAMPLES: usize = 64;

/// A round light source as a point on a surface sees it.
#[derive(Clone, Copy, Debug)]
pub(super) struct Source {
    /// The unit direction to the source's centre.
    pub(super) direction: DVec3,
    /// The sine of the angle the source spans around `direction`: its
    /// radius over its distance for a sphere, of its angular radius for the
    /// sun, 0 for a point.
    pub(super) sin: f64,
    /// The illuminance it brings to a surface facing it, in lux per channel.
    pub(super) illuminance: DVec3,
}

/// GGX's normal distribution at `alpha`, the perceptual roughness squared.
fn ggx(n_dot_h: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    a2 / (PI * denom * denom)
}

/// Schlick-Smith masking of both directions.
fn smith(n_dot_v: f64, n_dot_l: f64, roughness: f64) -> f64 {
    let k = (roughness + 1.0).powi(2) / 8.0;
    n_dot_v / (n_dot_v * (1.0 - k) + k) * n_dot_l / (n_dot_l * (1.0 - k) + k)
}

/// The BRDF of `surface` facing `normal` times the cosine at the light, for
/// light arriving from the unit direction `light` and leaving toward `view`.
fn shaded(surface: &Surface, normal: DVec3, view: DVec3, light: DVec3) -> DVec3 {
    let n_dot_l = normal.dot(light);
    if n_dot_l <= 0.0 {
        return DVec3::ZERO;
    }
    let roughness = surface.roughness.max(0.04);
    let n_dot_v = normal.dot(view).max(1e-6);
    let half = (view + light).normalize();
    let f0 = DVec3::splat(0.04).lerp(surface.base, surface.metallic);
    let fresnel = f0 + (DVec3::ONE - f0) * (1.0 - view.dot(half)).clamp(0.0, 1.0).powi(5);
    let specular = fresnel
        * ggx(normal.dot(half).max(0.0), roughness * roughness)
        * smith(n_dot_v, n_dot_l, roughness)
        / (4.0 * n_dot_v * n_dot_l);
    let diffuse = (DVec3::ONE - fresnel) * (1.0 - surface.metallic) * surface.base / PI;
    (diffuse + specular) * n_dot_l
}

/// The radiance `surface` facing `normal` reflects from `source` toward the
/// unit `view` direction. The cone must clear the surface's horizon.
pub(super) fn reflected(source: &Source, surface: &Surface, normal: DVec3, view: DVec3) -> DVec3 {
    if source.sin <= 0.0 {
        return shaded(surface, normal, view, source.direction) * source.illuminance;
    }
    // One radiance over the cone brings pi sin^2 times it to a surface
    // facing the source.
    let radiance = source.illuminance / (PI * source.sin * source.sin);
    let cos_edge = (1.0 - source.sin * source.sin).sqrt();
    let (axis_x, axis_y) = source.direction.any_orthonormal_pair();
    let n = SAMPLES as f64;
    // Cells of equal solid angle: even steps in the cosine and around.
    let cell = 2.0 * PI * (1.0 - cos_edge) / (n * n);
    let mut sum = DVec3::ZERO;
    for i in 0..SAMPLES {
        let cos = 1.0 - (i as f64 + 0.5) / n * (1.0 - cos_edge);
        let sin = (1.0 - cos * cos).max(0.0).sqrt();
        for j in 0..SAMPLES {
            let around = 2.0 * PI * (j as f64 + 0.5) / n;
            let light = axis_x * (sin * around.cos())
                + axis_y * (sin * around.sin())
                + source.direction * cos;
            sum += shaded(surface, normal, view, light);
        }
    }
    sum * cell * radiance
}
