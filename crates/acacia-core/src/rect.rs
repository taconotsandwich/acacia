use core::fmt;
use serde::{Deserialize, Serialize};

use crate::Vector2;

/// A 2D axis-aligned rectangle defined by its origin (`x`, `y`) and size (`width`, `height`).
///
/// The origin is the minimum corner. A rectangle with a negative width or
/// height is empty: it contains no point and overlaps nothing.
#[repr(C)]
#[derive(Debug, Clone, Copy, Default, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "RectRepr")]
pub struct Rect {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

#[derive(Deserialize)]
#[serde(rename = "Rect", deny_unknown_fields)]
struct RectRepr {
    x: f32,
    y: f32,
    width: f32,
    height: f32,
}

impl TryFrom<RectRepr> for Rect {
    type Error = &'static str;

    fn try_from(repr: RectRepr) -> Result<Self, Self::Error> {
        let RectRepr { x, y, width, height } = repr;
        Self::try_new(x, y, width, height).ok_or(NOT_FINITE)
    }
}

const NOT_FINITE: &str = "Rect origin and size must be finite";

impl Rect {
    /// Zero-sized rectangle at the origin.
    pub const ZERO: Self = Self::new(0.0, 0.0, 0.0, 0.0);

    /// Creates a rectangle from its origin and size.
    ///
    /// # Panics
    ///
    /// When a number is not finite.
    pub const fn new(x: f32, y: f32, width: f32, height: f32) -> Self {
        match Self::try_new(x, y, width, height) {
            Some(rect) => rect,
            None => panic!("{}", NOT_FINITE),
        }
    }

    const fn try_new(x: f32, y: f32, width: f32, height: f32) -> Option<Self> {
        if x.is_finite() && y.is_finite() && width.is_finite() && height.is_finite() {
            Some(Self { x, y, width, height })
        } else {
            None
        }
    }

    pub(crate) const fn unchecked(x: f32, y: f32, width: f32, height: f32) -> Self {
        Self { x, y, width, height }
    }

    /// Creates a rectangle from its minimum and maximum corners; it is empty
    /// when `min` passes `max` on an axis.
    ///
    /// # Panics
    ///
    /// When a corner or the size is not finite.
    pub const fn from_min_max(min: Vector2, max: Vector2) -> Self {
        Self::new(min.x, min.y, max.x - min.x, max.y - min.y)
    }

    /// Creates a rectangle from its center and half-extents; it is empty when
    /// one is negative.
    ///
    /// # Panics
    ///
    /// When a corner or the size is not finite.
    pub fn from_center_half_extents(center: Vector2, half_extents: Vector2) -> Self {
        Self::from_min_max(center - half_extents, center + half_extents)
    }

    /// Creates a rectangle from its center and full size; it is empty when a
    /// side is negative.
    ///
    /// # Panics
    ///
    /// When a corner or the size is not finite.
    pub fn from_center_size(center: Vector2, size: Vector2) -> Self {
        Self::from_center_half_extents(center, size * 0.5)
    }

    /// Smallest x of the rectangle.
    pub const fn x(self) -> f32 {
        self.x
    }

    /// Smallest y of the rectangle.
    pub const fn y(self) -> f32 {
        self.y
    }

    /// Extent along x.
    pub const fn width(self) -> f32 {
        self.width
    }

    /// Extent along y.
    pub const fn height(self) -> f32 {
        self.height
    }

    /// Origin position `(x, y)`.
    pub fn position(self) -> Vector2 {
        Vector2::new(self.x, self.y)
    }

    /// Extent `(width, height)`.
    pub fn size(self) -> Vector2 {
        Vector2::new(self.width, self.height)
    }

    /// Half the extent, `size * 0.5`.
    pub fn half_extents(self) -> Vector2 {
        self.size() * 0.5
    }

    /// Minimum corner `(x, y)`.
    pub fn min(self) -> Vector2 {
        self.position()
    }

    /// Maximum corner `(x + width, y + height)`.
    pub fn max(self) -> Vector2 {
        Vector2::new(self.x + self.width, self.y + self.height)
    }

    /// Geometric center of the rectangle.
    pub fn center(self) -> Vector2 {
        Vector2::new(self.x + self.width * 0.5, self.y + self.height * 0.5)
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
        Self::between(self.min().min(other.min()), self.max().max(other.max()))
    }

    /// This rectangle grown to contain `point`; the zero-sized rectangle at
    /// `point` when `self` is empty.
    pub fn merged_with_point(self, point: Vector2) -> Self {
        if self.is_empty() {
            return Self::between(point, point);
        }
        Self::between(self.min().min(point), self.max().max(point))
    }

    fn between(min: Vector2, max: Vector2) -> Self {
        Self::unchecked(min.x, min.y, max.x - min.x, max.y - min.y)
    }

    /// Clamps `point` to the nearest point inside this rectangle.
    pub fn closest_point(self, point: Vector2) -> Vector2 {
        point.clamp(self.min(), self.max())
    }

    /// Returns `true` when `point` lies within this rectangle (inclusive of edges).
    pub fn contains(self, point: Vector2) -> bool {
        point.x >= self.x && point.x <= self.x + self.width && point.y >= self.y && point.y <= self.y + self.height
    }

    /// Returns `true` when `point` lies inside `[min, max)`: the minimum
    /// edges are inside and the maximum edges are not.
    pub fn contains_half_open(self, point: Vector2) -> bool {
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
    pub fn intersects_circle(self, center: Vector2, radius: f32) -> bool {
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
