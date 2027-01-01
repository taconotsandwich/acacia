use serde::{Deserialize, Serialize};

use crate::Vector3;

/// A 3D axis-aligned bounding box defined by its minimum and maximum corners.
///
/// A box whose minimum passes its maximum on an axis is empty: it contains no
/// point, overlaps nothing and adds nothing to a union.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "Aabb3DRepr")]
pub struct Aabb3D {
    min: Vector3,
    max: Vector3,
}

#[derive(Deserialize)]
#[serde(rename = "Aabb3D", deny_unknown_fields)]
struct Aabb3DRepr {
    min: Vector3,
    max: Vector3,
}

impl TryFrom<Aabb3DRepr> for Aabb3D {
    type Error = &'static str;

    fn try_from(repr: Aabb3DRepr) -> Result<Self, Self::Error> {
        let Aabb3DRepr { min, max } = repr;
        let stored = Self { min, max };
        if stored == Self::EMPTY || (min.is_finite() && max.is_finite()) {
            Ok(stored)
        } else {
            Err("Aabb3D corners must be finite")
        }
    }
}

impl Aabb3D {
    /// Zero-sized bounding box at the origin.
    pub const ZERO: Self = Self {
        min: Vector3::ZERO,
        max: Vector3::ZERO,
    };

    /// The empty box, which a union or a point replaces.
    pub const EMPTY: Self = Self {
        min: Vector3::splat(f32::INFINITY),
        max: Vector3::splat(f32::NEG_INFINITY),
    };

    /// The box from `min` to `max`, empty when `min` passes `max` on an axis.
    ///
    /// # Panics
    ///
    /// When a corner is not finite.
    pub const fn new(min: Vector3, max: Vector3) -> Self {
        assert!(min.is_finite() && max.is_finite(), "Aabb3D corners must be finite");
        Self { min, max }
    }

    /// The same box as [`Self::new`].
    ///
    /// # Panics
    ///
    /// When a corner is not finite.
    pub const fn from_min_max(min: Vector3, max: Vector3) -> Self {
        Self::new(min, max)
    }

    /// The box of `half_extents` around `center`, empty when one is negative.
    ///
    /// # Panics
    ///
    /// When a corner of the box is not finite.
    pub fn from_center_half_extents(center: Vector3, half_extents: Vector3) -> Self {
        Self::new(center - half_extents, center + half_extents)
    }

    /// The box of `size` around `center`, empty when a side is negative.
    ///
    /// # Panics
    ///
    /// When a corner of the box is not finite.
    pub fn from_center_size(center: Vector3, size: Vector3) -> Self {
        Self::from_center_half_extents(center, size * 0.5)
    }

    pub(crate) const fn unchecked(min: Vector3, max: Vector3) -> Self {
        Self { min, max }
    }

    /// The minimum corner.
    pub const fn min(&self) -> Vector3 {
        self.min
    }

    /// The maximum corner.
    pub const fn max(&self) -> Vector3 {
        self.max
    }

    /// Geometric center `(min + max) * 0.5`.
    pub fn center(&self) -> Vector3 {
        (self.min + self.max) * 0.5
    }

    /// Symmetric half-extents `(max - min) * 0.5`.
    pub fn half_extents(&self) -> Vector3 {
        (self.max - self.min) * 0.5
    }

    /// Full extent `max - min`.
    pub fn size(&self) -> Vector3 {
        self.max - self.min
    }

    /// Returns `true` when any axis has `min > max`.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y || self.min.z > self.max.z
    }

    /// Total surface area of the box faces, or 0 when the box is empty.
    pub fn surface_area(&self) -> f32 {
        if self.is_empty() {
            return 0.0;
        }
        let s = self.size();
        2.0 * (s.x * s.y + s.y * s.z + s.z * s.x)
    }

    /// Volume of the box, or 0 when it is empty.
    pub fn volume(&self) -> f32 {
        if self.is_empty() {
            return 0.0;
        }
        let s = self.size();
        s.x * s.y * s.z
    }

    /// The smallest box enclosing `self` and `other`. An empty box adds nothing.
    pub fn union(&self, other: &Self) -> Self {
        if self.is_empty() {
            return *other;
        }
        if other.is_empty() {
            return *self;
        }
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// This box grown to contain `p`; the zero-sized box at `p` when `self` is
    /// empty.
    pub fn merged_with_point(&self, p: Vector3) -> Self {
        self.union(&Self { min: p, max: p })
    }

    /// Returns `true` when `p` lies inside the box (inclusive of faces).
    pub fn contains_point(&self, p: Vector3) -> bool {
        let [min, p, max] = [self.min, p, self.max].map(Vector3::to_array);
        (0..3).all(|axis| min[axis] <= p[axis] && p[axis] <= max[axis])
    }

    /// Returns `true` when this box overlaps `other` (inclusive of touching faces).
    pub fn intersects(&self, other: &Self) -> bool {
        let [min, max] = [self.min, self.max].map(Vector3::to_array);
        let [other_min, other_max] = [other.min, other.max].map(Vector3::to_array);
        (0..3).all(|axis| min[axis] <= other_max[axis] && other_min[axis] <= max[axis])
    }

    /// Returns `true` when this box intersects a sphere at `center` with `radius`.
    pub fn intersects_sphere(&self, center: Vector3, radius: f32) -> bool {
        let closest = self.closest_point(center);
        (closest - center).length_squared() <= radius * radius
    }

    /// Clamps `p` to the nearest point inside this box.
    pub fn closest_point(&self, p: Vector3) -> Vector3 {
        p.clamp(self.min, self.max)
    }

    /// Returns the eight corner points of the box.
    pub fn corners(&self) -> [Vector3; 8] {
        let mn = self.min;
        let mx = self.max;
        [
            Vector3::new(mn.x, mn.y, mn.z),
            Vector3::new(mx.x, mn.y, mn.z),
            Vector3::new(mn.x, mx.y, mn.z),
            Vector3::new(mx.x, mx.y, mn.z),
            Vector3::new(mn.x, mn.y, mx.z),
            Vector3::new(mx.x, mn.y, mx.z),
            Vector3::new(mn.x, mx.y, mx.z),
            Vector3::new(mx.x, mx.y, mx.z),
        ]
    }
}

#[cfg(test)]
#[path = "tests/aabb3d/mod.rs"]
mod tests;
