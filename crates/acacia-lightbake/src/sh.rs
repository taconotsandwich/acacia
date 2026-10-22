//! L1 spherical harmonics: the four coefficients a probe stores per channel.

use std::f32::consts::PI;

use glam::Vec3;

/// The real SH basis constant of band 0, `1 / (2 sqrt(pi))`.
const Y0: f32 = 0.282_094_8;
/// The real SH basis constant of band 1, `sqrt(3) / (2 sqrt(pi))`.
const Y1: f32 = 0.488_602_5;

/// Radiance projected onto L1 spherical harmonics, one RGB value per
/// coefficient, in the order `Y00, Y1-1 (y), Y10 (z), Y11 (x)`.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct ShL1 {
    pub coefficients: [Vec3; 4],
}

impl ShL1 {
    /// The basis functions evaluated in the unit direction `direction`.
    pub fn basis(direction: Vec3) -> [f32; 4] {
        [Y0, Y1 * direction.y, Y1 * direction.z, Y1 * direction.x]
    }

    /// Accumulate `radiance` arriving from `direction`, weighted by `weight`.
    pub fn add_sample(&mut self, direction: Vec3, radiance: Vec3, weight: f32) {
        for (coefficient, basis) in self.coefficients.iter_mut().zip(Self::basis(direction)) {
            *coefficient += radiance * (basis * weight);
        }
    }

    /// The projected radiance arriving from `direction`.
    pub fn radiance(&self, direction: Vec3) -> Vec3 {
        self.coefficients
            .iter()
            .zip(Self::basis(direction))
            .map(|(&coefficient, basis)| coefficient * basis)
            .sum()
    }

    /// The irradiance on a surface facing `normal`: the projected radiance
    /// convolved with the clamped cosine (Ramamoorthi and Hanrahan 2001).
    /// A uniform radiance `L` gives `pi L`.
    pub fn irradiance(&self, normal: Vec3) -> Vec3 {
        let [c0, c1, c2, c3] = self.coefficients;
        c0 * (PI * Y0) + (c1 * normal.y + c2 * normal.z + c3 * normal.x) * (2.0 * PI / 3.0 * Y1)
    }
}

#[cfg(test)]
#[path = "tests/sh/mod.rs"]
mod tests;
