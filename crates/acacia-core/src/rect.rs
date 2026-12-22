use core::fmt;
use glam::Vec2;
use serde::{Deserialize, Serialize};

/// A 2D axis-aligned rectangle defined by its origin (`x`, `y`) and size (`width`, `height`).
///
/// The origin is the minimum corner. A rectangle with a negative width or
/// height is empty: it contains no point and overlaps nothing.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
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

    /// Creates a rectangle from its center and half-extents.
    pub fn from_center_half_extents(center: Vec2, half_extents: Vec2) -> Self {
        Self::from_min_max(center - half_extents, center + half_extents)
    }

    /// Creates a rectangle from its center and full size.
    pub fn from_center_size(center: Vec2, size: Vec2) -> Self {
        Self::from_center_half_extents(center, size * 0.5)
    }

    /// Origin position `(x, y)`.
    pub fn position(self) -> Vec2 {
        Vec2::new(self.x, self.y)
    }

    /// Extent `(width, height)`.
    pub fn size(self) -> Vec2 {
        Vec2::new(self.width, self.height)
    }

    /// Half the extent, `size * 0.5`.
    pub fn half_extents(self) -> Vec2 {
        self.size() * 0.5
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

    /// `width * height`, or `0` when the rectangle is empty.
    pub fn area(self) -> f32 {
        if self.is_empty() { 0.0 } else { self.width * self.height }
    }

    /// Returns `true` when the width or the height is negative.
    pub fn is_empty(self) -> bool {
        self.width < 0.0 || self.height < 0.0
    }

    /// The smallest rectangle enclosing `self` and `other`. An empty
    /// rectangle adds nothing.
    pub fn union(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self::from_min_max(self.min().min(other.min()), self.max().max(other.max()))
    }

    /// This rectangle grown to contain `point`; the zero-sized rectangle at
    /// `point` when `self` is empty.
    pub fn merged_with_point(self, point: Vec2) -> Self {
        if self.is_empty() {
            return Self::from_min_max(point, point);
        }
        Self::from_min_max(self.min().min(point), self.max().max(point))
    }

    /// Clamps `point` to the nearest point inside this rectangle.
    pub fn closest_point(self, point: Vec2) -> Vec2 {
        point.clamp(self.min(), self.max())
    }

    /// Returns `true` when `point` lies within this rectangle (inclusive of edges).
    pub fn contains(self, point: Vec2) -> bool {
        point.x >= self.x && point.x <= self.x + self.width && point.y >= self.y && point.y <= self.y + self.height
    }

    /// Returns `true` when `point` lies inside `[min, max)`: the minimum
    /// edges are inside and the maximum edges are not.
    pub fn contains_half_open(self, point: Vec2) -> bool {
        point.x >= self.x && point.x < self.x + self.width && point.y >= self.y && point.y < self.y + self.height
    }

    /// Returns `true` when this rectangle overlaps `other` (inclusive of edges).
    pub fn intersects(self, other: Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.x <= other.x + other.width
            && self.x + self.width >= other.x
            && self.y <= other.y + other.height
            && self.y + self.height >= other.y
    }

    /// Returns `true` when this rectangle overlaps `other` by more than a
    /// shared edge.
    pub fn intersects_open(self, other: Self) -> bool {
        !self.is_empty()
            && !other.is_empty()
            && self.x < other.x + other.width
            && self.x + self.width > other.x
            && self.y < other.y + other.height
            && self.y + self.height > other.y
    }

    /// Returns `true` when this rectangle overlaps the circle at `center`
    /// with `radius` (inclusive of touching).
    pub fn intersects_circle(self, center: Vec2, radius: f32) -> bool {
        if self.is_empty() {
            return false;
        }
        (self.closest_point(center) - center).length_squared() <= radius * radius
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
