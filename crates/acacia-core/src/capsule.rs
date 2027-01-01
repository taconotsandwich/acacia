use serde::{Deserialize, Serialize};

use crate::{Geometry3D, Vector3};

/// A solid capsule: every point within `radius` of the segment from `start`
/// to `end`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "CapsuleRepr")]
pub struct Capsule {
    start: Vector3,
    end: Vector3,
    radius: f32,
}

#[derive(Deserialize)]
#[serde(rename = "Capsule", deny_unknown_fields)]
struct CapsuleRepr {
    start: Vector3,
    end: Vector3,
    radius: f32,
}

impl TryFrom<CapsuleRepr> for Capsule {
    type Error = &'static str;

    fn try_from(repr: CapsuleRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.start, repr.end, repr.radius).ok_or(REFUSED)
    }
}

const REFUSED: &str = "Capsule ends must be finite, and its radius finite and not negative";

impl Capsule {
    /// A capsule of `radius` around the segment from `start` to `end`.
    ///
    /// # Panics
    ///
    /// When an end is not finite, or `radius` is not finite or negative.
    pub const fn new(start: Vector3, end: Vector3, radius: f32) -> Self {
        match Self::try_new(start, end, radius) {
            Some(capsule) => capsule,
            None => panic!("{}", REFUSED),
        }
    }

    const fn try_new(start: Vector3, end: Vector3, radius: f32) -> Option<Self> {
        if start.is_finite() && end.is_finite() && radius.is_finite() && radius >= 0.0 {
            Some(Self { start, end, radius })
        } else {
            None
        }
    }

    /// Where the segment starts.
    pub const fn start(&self) -> Vector3 {
        self.start
    }

    /// Where the segment ends.
    pub const fn end(&self) -> Vector3 {
        self.end
    }

    /// The radius around the segment, never negative.
    pub const fn radius(&self) -> f32 {
        self.radius
    }

    /// Whether `point` lies inside the capsule or on its surface.
    pub fn contains_point(&self, point: Vector3) -> bool {
        let axis = Geometry3D::closest_point_on_segment(self.start, self.end, point);
        (point - axis).length_squared() <= self.radius * self.radius
    }

    /// The point of the solid capsule closest to `point`: `point` itself when inside.
    pub fn closest_point(&self, point: Vector3) -> Vector3 {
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
