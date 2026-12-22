use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::ray::{round_entry, slab_entry};
use crate::{Circle, Rect};

/// A 2D ray defined by an origin point and a direction.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Ray2D {
    /// The starting point of the ray.
    pub origin: Vec2,
    /// The direction of the ray.
    pub direction: Vec2,
}

impl Ray2D {
    /// Construct a ray from an `origin` and `direction`.
    pub const fn new(origin: Vec2, direction: Vec2) -> Self {
        Self { origin, direction }
    }

    /// Returns the point at `distance` along the ray.
    pub fn get_point(&self, distance: f32) -> Vec2 {
        self.origin + self.direction * distance
    }

    /// The point of the ray closest to `point`.
    pub fn closest_point(&self, point: Vec2) -> Vec2 {
        let length_squared = self.direction.length_squared();
        if length_squared <= 0.0 {
            return self.origin;
        }
        self.get_point(((point - self.origin).dot(self.direction) / length_squared).max(0.0))
    }

    /// The distance along the ray, in multiples of `direction`, at which it
    /// enters `rect`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_rect(&self, rect: &Rect) -> Option<f32> {
        slab_entry(
            self.origin.to_array(),
            self.direction.to_array(),
            rect.min().to_array(),
            rect.max().to_array(),
        )
    }

    /// The distance along the ray, in multiples of `direction`, at which it
    /// enters `circle`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_circle(&self, circle: &Circle) -> Option<f32> {
        let offset = self.origin - circle.center;
        round_entry(
            offset.dot(self.direction),
            offset.length_squared() - circle.radius * circle.radius,
            self.direction.length_squared(),
        )
    }

    /// The distance along the ray, in multiples of `direction`, at which it
    /// crosses the segment from `start` to `end`. `None` when it misses or
    /// runs parallel to the segment.
    pub fn intersect_segment(&self, start: Vec2, end: Vec2) -> Option<f32> {
        let edge = end - start;
        let denominator = self.direction.perp_dot(edge);
        if denominator == 0.0 {
            return None;
        }
        let offset = start - self.origin;
        let distance = offset.perp_dot(edge) / denominator;
        let along_edge = offset.perp_dot(self.direction) / denominator;
        (distance >= 0.0 && (0.0..=1.0).contains(&along_edge)).then_some(distance)
    }
}

#[cfg(test)]
#[path = "tests/ray2d.rs"]
mod tests;
