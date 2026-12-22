use glam::Vec3;
use serde::{Deserialize, Serialize};

use crate::Geometry3D;

/// A solid capsule: every point within `radius` of the segment from `start`
/// to `end`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Capsule {
    pub start: Vec3,
    pub end: Vec3,
    pub radius: f32,
}

impl Capsule {
    /// A capsule of `radius` around the segment from `start` to `end`.
    pub const fn new(start: Vec3, end: Vec3, radius: f32) -> Self {
        Self { start, end, radius }
    }

    /// Whether `point` lies inside the capsule or on its surface.
    pub fn contains_point(&self, point: Vec3) -> bool {
        let axis = Geometry3D::closest_point_on_segment(self.start, self.end, point);
        (point - axis).length_squared() <= self.radius * self.radius
    }

    /// The point of the solid capsule closest to `point`: `point` itself when inside.
    pub fn closest_point(&self, point: Vec3) -> Vec3 {
        let axis = Geometry3D::closest_point_on_segment(self.start, self.end, point);
        let offset = point - axis;
        let distance = offset.length();
        if distance <= self.radius {
            point
        } else {
            axis + offset * (self.radius / distance)
        }
    }
}

#[cfg(test)]
#[path = "tests/capsule.rs"]
mod tests;
