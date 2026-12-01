use core::fmt;
use glam::Vec2;
use serde::{Deserialize, Serialize};

use crate::Aabb2D;

/// A 2D axis-aligned rectangle defined by its origin (`x`, `y`) and size (`width`, `height`).
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl Rect {
    /// Zero-sized rectangle at the origin.
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    /// Creates a rectangle from origin coordinates and size.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    /// Creates a rectangle from minimum and maximum corners.
    pub fn from_min_max(min: Vec2, max: Vec2) -> Self {
        Self::new(min.x, min.y, max.x - min.x, max.y - min.y)
    }

    /// Origin position `(x, y)`.
    pub fn position(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// Extent `(width, height)`.
    pub fn size(self) -> Vec2 {
        Vec2::new(self.width, self.height)
    }

    /// Minimum corner `(x, y)`.
    pub fn min(self) -> Vec2 {
        self.position()
    }

    /// Maximum corner `(x + width, y + height)`.
    pub fn max(self) -> Vec2 {
        Vec2::new(self.x + self.width, self.y + self.height)
    }

    /// Geometric center of the rectangle.
    pub fn center(self) -> Vec2 {
        Vec2::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
    }

    /// Returns `true` when `point` lies within this rectangle (inclusive of edges).
    pub fn contains(self, point: Vec2) -> bool {
        point.x >= self.x && point.x <= self.x + self.width && point.y >= self.y && point.y <= self.y + self.height
    }

    /// Returns `true` when this rectangle overlaps `other` (inclusive of edges).
    pub fn intersects(self, other: Self) -> bool {
        self.x <= other.x + other.width
            && self.x + self.width >= other.x
            && self.y <= other.y + other.height
            && self.y + self.height >= other.y
    }

    /// Converts this rectangle into a min/max [`Aabb2D`].
    pub fn to_aabb(self) -> Aabb2D {
        Aabb2D::new(self.min(), self.max())
    }
}

impl fmt::Display for Rect {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Rect({:.2}, {:.2}, {:.2}, {:.2})",
            self.x, self.y, self.width, self.height
        )
    }
}

#[cfg(test)]
#[path = "tests/rect/mod.rs"]
mod tests;
