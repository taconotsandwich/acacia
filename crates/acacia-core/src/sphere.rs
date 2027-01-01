use serde::{Deserialize, Serialize};

use crate::Vector3;

/// A solid sphere: every point within `radius` of `center`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "SphereRepr")]
pub struct Sphere {
    center: Vector3,
    radius: f32,
}

#[derive(Deserialize)]
#[serde(rename = "Sphere", deny_unknown_fields)]
struct SphereRepr {
    center: Vector3,
    radius: f32,
}

impl TryFrom<SphereRepr> for Sphere {
    type Error = &'static str;

    fn try_from(repr: SphereRepr) -> Result<Self, Self::Error> {
        Self::try_new(repr.center, repr.radius).ok_or(REFUSED)
    }
}

const REFUSED: &str = "Sphere center must be finite, and its radius finite and not negative";

impl Sphere {
    /// A sphere of `radius` around `center`.
    ///
    /// # Panics
    ///
    /// When `center` is not finite, or `radius` is not finite or negative.
    pub const fn new(center: Vector3, radius: f32) -> Self {
        match Self::try_new(center, radius) {
            Some(sphere) => sphere,
            None => panic!("{}", REFUSED),
        }
    }

    const fn try_new(center: Vector3, radius: f32) -> Option<Self> {
        if center.is_finite() && radius.is_finite() && radius >= 0.0 {
            Some(Self { center, radius })
        } else {
            None
        }
    }

    /// The center of the sphere.
    pub const fn center(&self) -> Vector3 {
        self.center
    }

    /// The radius of the sphere, never negative.
    pub const fn radius(&self) -> f32 {
        self.radius
    }

    /// Whether `point` lies inside the sphere or on its surface.
    pub fn contains_point(&self, point: Vector3) -> bool {
        (point - self.center).length_squared() <= self.radius * self.radius
    }

    /// The point of the solid sphere closest to `point`: `point` itself when inside.
    pub fn closest_point(&self, point: Vector3) -> Vector3 {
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
#[path = "tests/sphere.rs"]
mod tests;
