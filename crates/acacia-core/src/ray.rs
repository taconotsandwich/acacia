use glam::Vec3;
use serde::{Deserialize, Serialize};

/// A ray defined by an origin point and a direction.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ray {
    /// The starting point of the ray.
    pub origin: Vec3,
    /// The direction of the ray.
    pub direction: Vec3,
}

impl Ray {
    /// Construct a ray from an `origin` and `direction`.
    pub const fn new(origin: Vec3, direction: Vec3) -> Self {
        Self { origin, direction }
    }

    /// Returns the point at `distance` along the ray.
    pub fn get_point(&self, distance: f32) -> Vec3 {
        self.origin + self.direction * distance
    }
}

#[cfg(test)]
#[path = "tests/ray/mod.rs"]
mod tests;
