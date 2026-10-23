//! The light an area light reflects off a PBR surface, integrated over the
//! light's area in f64: what the GPU's linearly transformed cosines are
//! checked against.
//!
//! The shading model is the one `shaders/pbr/shading/area.wgsl` follows:
//! isotropic GGX specular with height-correlated Smith masking and Schlick
//! Fresnel from F0 to F90, over Lambert diffuse weighted by one minus the
//! Fresnel at the view and by one minus the metallic.

use std::f64::consts::PI;

use glam::{DQuat, DVec2, DVec3};

/// Samples along each side of the light's area.
const SAMPLES: usize = 96;

/// The shape of an emitter facing +Z of its rotation, X and Y its axes.
#[derive(Clone, Copy, Debug)]
pub(super) enum Shape {
    Rect { width: f64, height: f64 },
    Disc { radius: f64 },
}

impl Shape {
    pub(super) fn area(self) -> f64 {
        match self {
            Shape::Rect { width, height } => width * height,
            Shape::Disc { radius } => PI * radius * radius,
        }
    }

    /// Points on the shape in its plane, each with the area it stands for:
    /// cell centres of a grid over a rect, of rings and sectors of equal
    /// area over a disc.
    fn samples(self) -> Vec<(DVec2, f64)> {
        let n = SAMPLES as f64;
        let cell = self.area() / (n * n);
        (0..SAMPLES)
            .flat_map(|i| (0..SAMPLES).map(move |j| (i as f64 + 0.5, j as f64 + 0.5)))
            .map(|(i, j)| {
                let point = match self {
                    Shape::Rect { width, height } => {
                        DVec2::new((i / n - 0.5) * width, (j / n - 0.5) * height)
                    }
                    Shape::Disc { radius } => {
                        let (sin, cos) = (2.0 * PI * j / n).sin_cos();
                        radius * (i / n).sqrt() * DVec2::new(cos, sin)
                    }
                };
                (point, cell)
            })
            .collect()
    }
}

/// A one-sided emitter of uniform `radiance` (colour times luminance, in
/// nits).
#[derive(Clone, Copy, Debug)]
pub(super) struct Emitter {
    pub(super) shape: Shape,
    pub(super) position: DVec3,
    pub(super) rotation: DQuat,
    pub(super) radiance: DVec3,
}

/// A surface's base colour, metallic and perceptual roughness, with the
/// specular lobe at rest (F0 0.04, F90 1).
#[derive(Clone, Copy, Debug)]
pub(super) struct Surface {
    pub(super) base: DVec3,
    pub(super) metallic: f64,
    pub(super) roughness: f64,
}

/// GGX's normal distribution at `alpha`, the perceptual roughness squared.
fn ggx(n_dot_h: f64, alpha: f64) -> f64 {
    let a2 = alpha * alpha;
    let denom = n_dot_h * n_dot_h * (a2 - 1.0) + 1.0;
    a2 / (PI * denom * denom)
}

/// Smith's Lambda for GGX at the cosine `mu`.
fn lambda(mu: f64, alpha: f64) -> f64 {
    let tan2 = (1.0 - mu * mu) / (mu * mu);
    0.5 * (-1.0 + (1.0 + alpha * alpha * tan2).sqrt())
}

fn schlick(cos: f64, f0: DVec3) -> DVec3 {
    f0 + (DVec3::ONE - f0) * (1.0 - cos).clamp(0.0, 1.0).powi(5)
}

/// The radiance `surface` at `point`, facing `normal`, reflects from
/// `emitter` toward the unit `view` direction.
pub(super) fn reflected(
    emitter: &Emitter,
    surface: &Surface,
    point: DVec3,
    normal: DVec3,
    view: DVec3,
) -> DVec3 {
    let facing = emitter.rotation * DVec3::Z;
    let axis_x = emitter.rotation * DVec3::X;
    let axis_y = emitter.rotation * DVec3::Y;
    let alpha = surface.roughness.max(0.04).powi(2);
    let n_dot_v = normal.dot(view).max(1e-4);
    let f0 = DVec3::splat(0.04).lerp(surface.base, surface.metallic);
    let diffuse =
        (DVec3::ONE - schlick(n_dot_v, f0)) * (1.0 - surface.metallic) * surface.base / PI;
    let mut sum = DVec3::ZERO;
    for (offset, area) in emitter.shape.samples() {
        let to_light = emitter.position + axis_x * offset.x + axis_y * offset.y - point;
        let distance2 = to_light.length_squared();
        let light = to_light / distance2.sqrt();
        let n_dot_l = normal.dot(light);
        let emitted = -facing.dot(light);
        if n_dot_l <= 0.0 || emitted <= 0.0 {
            continue;
        }
        let solid_angle = area * emitted / distance2;
        let half = (light + view).normalize();
        let masking = 1.0 / (1.0 + lambda(n_dot_v, alpha) + lambda(n_dot_l, alpha));
        let specular = schlick(view.dot(half), f0) * ggx(normal.dot(half), alpha) * masking
            / (4.0 * n_dot_v * n_dot_l);
        sum += (diffuse + specular) * n_dot_l * solid_angle;
    }
    sum * emitter.radiance
}
