use acacia_core::Vector3;
use acacia_core::engine::{ToGlam, ToScript};

use super::AtmosphereMedium;

/// Trapezoid steps the optical-depth integral takes along a ray. Bruneton's
/// reference implementation uses the same count; it holds a zenith ray within
/// 1e-4 of the closed form for Earth's scale heights, and the steps stay
/// shorter than the aerosol layer even along the horizon.
const OPTICAL_DEPTH_STEPS: u32 = 500;

impl AtmosphereMedium {
    /// Whether the ray from radius `r` with zenith cosine `mu` meets the
    /// ground.
    pub fn ray_hits_ground(&self, r: f32, mu: f32) -> bool {
        mu < 0.0 && r * r * (mu * mu - 1.0) + self.bottom_radius * self.bottom_radius >= 0.0
    }

    /// Distance from radius `r` along zenith cosine `mu` to the top of the
    /// atmosphere, km. Zero for a point at or above the top looking out.
    pub fn distance_to_top(&self, r: f32, mu: f32) -> f32 {
        let discriminant = r * r * (mu * mu - 1.0) + self.top_radius * self.top_radius;
        (-r * mu + discriminant.max(0.0).sqrt()).max(0.0)
    }

    /// Distance from radius `r` along zenith cosine `mu` to the ground, km.
    /// Only meaningful when [`Self::ray_hits_ground`] holds.
    pub fn distance_to_ground(&self, r: f32, mu: f32) -> f32 {
        let discriminant = r * r * (mu * mu - 1.0) + self.bottom_radius * self.bottom_radius;
        (-r * mu - discriminant.max(0.0).sqrt()).max(0.0)
    }

    /// Optical depth of the first `distance` km of the ray from radius `r`
    /// with zenith cosine `mu`, per primary.
    pub fn optical_depth(&self, r: f32, mu: f32, distance: f32) -> Vector3 {
        if distance <= 0.0 {
            return Vector3::ZERO;
        }
        let step = distance / OPTICAL_DEPTH_STEPS as f32;
        let mut depth = Vector3::ZERO;
        for index in 0..=OPTICAL_DEPTH_STEPS {
            let t = index as f32 * step;
            let weight = if index == 0 || index == OPTICAL_DEPTH_STEPS {
                0.5
            } else {
                1.0
            };
            depth += self.sample(self.altitude_along(r, mu, t)).extinction * weight;
        }
        depth * step
    }

    /// Fraction of light that survives the first `distance` km of the ray
    /// from radius `r` with zenith cosine `mu`, per primary.
    pub fn transmittance(&self, r: f32, mu: f32, distance: f32) -> Vector3 {
        (-self.optical_depth(r, mu, distance)).to_glam().exp().to_script()
    }

    /// Fraction of light that survives from radius `r` along zenith cosine
    /// `mu` to the top of the atmosphere, per primary, and so the share of
    /// sunlight arriving from that direction. Zero when the ray meets the
    /// ground first. A radius outside the atmosphere reads as its nearest
    /// boundary.
    pub fn transmittance_to_top(&self, r: f32, mu: f32) -> Vector3 {
        let r = r.clamp(self.bottom_radius, self.top_radius);
        if self.ray_hits_ground(r, mu) {
            return Vector3::ZERO;
        }
        self.transmittance(r, mu, self.distance_to_top(r, mu))
    }

    /// Altitude `t` km along the ray from radius `r` with zenith cosine `mu`.
    /// Written as a difference of squares over a sum so the subtraction of
    /// the planet's radius keeps its precision near the ground in `f32`.
    pub(crate) fn altitude_along(&self, r: f32, mu: f32, t: f32) -> f32 {
        let bottom = self.bottom_radius;
        let radius = (t * t + 2.0 * r * mu * t + r * r).max(0.0).sqrt();
        ((r - bottom) * (r + bottom) + t * (t + 2.0 * r * mu)) / (radius + bottom)
    }
}

#[cfg(test)]
#[path = "../tests/atmosphere/transmittance/mod.rs"]
mod tests;
