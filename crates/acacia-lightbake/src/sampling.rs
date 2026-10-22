//! Mapping uniform numbers in `[0, 1)^2` onto discs, cones and hemispheres.

use std::f32::consts::TAU;

use glam::{Vec2, Vec3};

/// A uniformly distributed point on the unit disc.
pub(crate) fn unit_disc(u: [f32; 2]) -> Vec2 {
    let radius = u[0].sqrt();
    let (sin, cos) = (TAU * u[1]).sin_cos();
    Vec2::new(radius * cos, radius * sin)
}

/// A direction in the hemisphere around the unit `axis`, with density
/// `cos(theta) / pi`.
pub(crate) fn cosine_hemisphere(axis: Vec3, u: [f32; 2]) -> Vec3 {
    let disc = unit_disc(u);
    let height = (1.0 - disc.length_squared()).max(0.0).sqrt();
    let (tangent, bitangent) = axis.any_orthonormal_pair();
    (tangent * disc.x + bitangent * disc.y + axis * height).normalize()
}

/// A uniformly distributed direction within `acos(cos_max)` of the unit
/// `axis`.
pub(crate) fn uniform_cone(axis: Vec3, cos_max: f32, u: [f32; 2]) -> Vec3 {
    let cos = 1.0 - u[0] * (1.0 - cos_max);
    let sin = (1.0 - cos * cos).max(0.0).sqrt();
    let (phi_sin, phi_cos) = (TAU * u[1]).sin_cos();
    let (tangent, bitangent) = axis.any_orthonormal_pair();
    (tangent * (sin * phi_cos) + bitangent * (sin * phi_sin) + axis * cos).normalize()
}

/// `vector` split into its unit direction and length, or `None` when it is
/// zero or not finite.
pub(crate) fn unit_and_length(vector: Vec3) -> Option<(Vec3, f32)> {
    let length = vector.length();
    (length > 0.0 && length.is_finite()).then(|| (vector / length, length))
}
