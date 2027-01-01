use serde::{Deserialize, Serialize};

use crate::ray::{round_entry, slab_entry};
use crate::{Circle, Rect, Vector2};

/// A 2D ray: a half-line from an origin along a direction of length 1, so a
/// distance along it is in the units of the scene.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Ray2DRepr")]
pub struct Ray2D {
    origin: Vector2,
    direction: Vector2,
}

#[derive(Deserialize)]
#[serde(rename = "Ray2D", deny_unknown_fields)]
struct Ray2DRepr {
    origin: Vector2,
    direction: Vector2,
}

impl TryFrom<Ray2DRepr> for Ray2D {
    type Error = &'static str;

    fn try_from(repr: Ray2DRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.origin, repr.direction).ok_or(REFUSED)
    }
}

const REFUSED: &str = "Ray2D origin and direction must be finite, and its direction not zero";

impl Ray2D {
    /// The ray from `origin` along `direction`, which is normalized.
    ///
    /// # Panics
    ///
    /// When `origin` or `direction` is not finite, or `direction` is zero;
    /// [`Self::try_new`] reports the same cases as `None`.
    pub fn new(origin: Vector2, direction: Vector2) -> Self {
        Self::try_new(origin, direction).unwrap_or_else(|| panic!("{REFUSED}"))
    }

    /// The ray from `origin` along `direction`, which is normalized, or `None`
    /// when `origin` or `direction` is not finite, or `direction` is zero.
    pub fn try_new(origin: Vector2, direction: Vector2) -> Option<Self> {
        // Scaled by its largest component first, a direction of any size has a
        // length that neither overflows nor vanishes.
        let largest = direction.abs().to_array().into_iter().fold(0.0, f32::max);
        if !origin.is_finite() || !direction.is_finite() || largest == 0.0 {
            return None;
        }
        Some(Self {
            origin,
            direction: (direction / largest).normalize(),
        })
    }

    /// Where the ray starts.
    pub const fn origin(&self) -> Vector2 {
        self.origin
    }

    /// Where the ray points, with length 1.
    pub const fn direction(&self) -> Vector2 {
        self.direction
    }

    /// Returns the point at `distance` along the ray.
    pub fn get_point(&self, distance: f32) -> Vector2 {
        self.origin + self.direction * distance
    }

    /// The point of the ray closest to `point`.
    pub fn closest_point(&self, point: Vector2) -> Vector2 {
        self.get_point((point - self.origin).dot(self.direction).max(0.0))
    }

    /// The distance along the ray at which it
    /// enters `rect`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_rect(&self, rect: &Rect) -> Option<f32> {
        slab_entry(
            self.origin.to_array(),
            self.direction.to_array(),
            rect.min().to_array(),
            rect.max().to_array(),
        )
    }

    /// The distance along the ray at which it
    /// enters `circle`; 0 when the origin is inside. `None` when it misses.
    pub fn intersect_circle(&self, circle: &Circle) -> Option<f32> {
        let offset = self.origin - circle.center();
        round_entry(
            offset.dot(self.direction),
            offset.length_squared() - circle.radius() * circle.radius(),
        )
    }

    /// The distance along the ray at which it
    /// crosses the segment from `start` to `end`. `None` when it misses or
    /// runs parallel to the segment.
    pub fn intersect_segment(&self, start: Vector2, end: Vector2) -> Option<f32> {
        let edge = end - start;
        let denominator = self.direction.cross(edge);
        if denominator == 0.0 {
            return None;
        }
        let offset = start - self.origin;
        let distance = offset.cross(edge) / denominator;
        let along_edge = offset.cross(self.direction) / denominator;
        (distance >= 0.0 && (0.0..=1.0).contains(&along_edge)).then_some(distance)
    }
}

#[cfg(test)]
#[path = "tests/ray2d.rs"]
mod tests;
