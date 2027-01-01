use serde::{Deserialize, Serialize};

use crate::Vector2;

/// A solid circle: every point within `radius` of `center`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "CircleRepr")]
pub struct Circle {
    center: Vector2,
    radius: f32,
}

#[derive(Deserialize)]
#[serde(rename = "Circle", deny_unknown_fields)]
struct CircleRepr {
    center: Vector2,
    radius: f32,
}

impl TryFrom<CircleRepr> for Circle {
    type Error = &'static str;

    fn try_from(repr: CircleRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.center, repr.radius).ok_or(REFUSED)
    }
}

const REFUSED: &str = "Circle center must be finite, and its radius finite and not negative";

impl Circle {
    /// A circle of `radius` around `center`.
    ///
    /// # Panics
    ///
    /// When `center` is not finite, or `radius` is not finite or negative.
    pub const fn new(center: Vector2, radius: f32) -> Self {
        match Self::try_new(center, radius) {
            Some(circle) => circle,
            None => panic!("{}", REFUSED),
        }
    }

    const fn try_new(center: Vector2, radius: f32) -> Option<Self> {
        if center.is_finite() && radius.is_finite() && radius >= 0.0 {
            Some(Self { center, radius })
        } else {
            None
        }
    }

    /// The center of the circle.
    pub const fn center(&self) -> Vector2 {
        self.center
    }

    /// The radius of the circle, never negative.
    pub const fn radius(&self) -> f32 {
        self.radius
    }

    /// Whether `point` lies inside the circle or on its edge.
    pub fn contains_point(&self, point: Vector2) -> bool {
        (point - self.center).length_squared() <= self.radius * self.radius
    }

    /// The point of the solid circle closest to `point`: `point` itself when inside.
    pub fn closest_point(&self, point: Vector2) -> Vector2 {
        let offset = point - self.center;
        let distance = offset.length();
        if distance <= self.radius {
            point
        } else {
            self.center + offset * (self.radius / distance)
        }
    }
}

#[cfg(test)]
#[path = "tests/circle.rs"]
mod tests;
