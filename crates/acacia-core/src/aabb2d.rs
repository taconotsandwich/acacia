use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::Rect;

/// A 2D axis-aligned bounding box defined by its minimum and maximum corners.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Aabb2D {
    pub min: Vec2,
    pub max: Vec2,
}

impl Aabb2D {
    /// Zero-sized bounding box at the origin.
    pub const ZERO: Self = Self {
        min: Vec2::ZERO,
        max: Vec2::ZERO,
    };

    /// Inverted sentinel box used as the identity element for point/box union.
    pub const EMPTY: Self = Self {
        min: Vec2::INFINITY,
        max: Vec2::NEG_INFINITY,
    };

    /// Construct from explicit `min` and `max` corners without debug-checking order.
    pub const fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    /// Construct from `min` and `max` corners, checking `min <= max` componentwise in debug builds.
    pub fn from_min_max(min: Vec2, max: Vec2) -> Self {
        debug_assert!(
            min.cmple(max).all(),
            "Aabb2D::from_min_max: min must be <= max componentwise"
        );
        Self { min, max }
    }

    /// Construct from center and symmetric half-extents.
    pub fn from_center_half_extents(center: Vec2, half_extents: Vec2) -> Self {
        Self {
            min: center - half_extents,
            max: center + half_extents,
        }
    }

    /// Construct from center and full size `(width, height)`.
    pub fn from_center_size(center: Vec2, size: Vec2) -> Self {
        Self::from_center_half_extents(center, size * 0.5)
    }

    /// Construct from an origin/size [`Rect`].
    pub fn from_rect(rect: Rect) -> Self {
        Self {
            min: rect.min(),
            max: rect.max(),
        }
    }

    /// Geometric center `(min + max) * 0.5`.
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Full extent `max - min`.
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// Symmetric half-extents `(max - min) * 0.5`.
    pub fn half_extents(&self) -> Vec2 {
        (self.max - self.min) * 0.5
    }

    /// Horizontal extent `max.x - min.x`.
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Vertical extent `max.y - min.y`.
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// Area of the bounding box.
    pub fn area(&self) -> f32 {
        let s = self.size();
        s.x * s.y
    }

    /// Returns `true` when any axis has `min > max`.
    pub fn is_empty(&self) -> bool {
        self.min.x > self.max.x || self.min.y > self.max.y
    }

    /// Returns the union of `self` and `other`.
    pub fn union(&self, other: &Self) -> Self {
        Self {
            min: self.min.min(other.min),
            max: self.max.max(other.max),
        }
    }

    /// Returns this box expanded to contain `p`.
    pub fn merged_with_point(&self, p: Vec2) -> Self {
        Self {
            min: self.min.min(p),
            max: self.max.max(p),
        }
    }

    /// Clamps `p` to the nearest point inside this box.
    pub fn closest_point(&self, p: Vec2) -> Vec2 {
        p.clamp(self.min, self.max)
    }

    /// Returns `true` when `p` lies inside the box (inclusive of edges).
    pub fn contains_point(&self, p: Vec2) -> bool {
        p.cmpge(self.min).all() && p.cmple(self.max).all()
    }

    /// Returns `true` when `p` lies inside `[min, max)` (inclusive min, exclusive max).
    pub fn contains_half_open(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x < self.max.x && p.y >= self.min.y && p.y < self.max.y
    }

    /// Returns `true` when this box overlaps `other` (inclusive of touching edges).
    pub fn intersects(&self, other: &Self) -> bool {
        self.min.cmple(other.max).all() && self.max.cmpge(other.min).all()
    }

    /// Returns `true` when this box strictly overlaps `other` (excluding edge-only touch).
    pub fn intersects_open(&self, other: &Self) -> bool {
        self.min.x < other.max.x && self.max.x > other.min.x && self.min.y < other.max.y && self.max.y > other.min.y
    }

    /// Returns `true` when this box intersects a circle at `center` with `radius`.
    pub fn intersects_circle(&self, center: Vec2, radius: f32) -> bool {
        let closest = self.closest_point(center);
        (closest - center).length_squared() <= radius * radius
    }

    /// Converts this box to an origin/size [`Rect`].
    pub fn to_rect(&self) -> Rect {
        Rect::from_min_max(self.min, self.max)
    }
}

#[cfg(test)]
#[path = "tests/aabb2d/mod.rs"]
mod tests;
