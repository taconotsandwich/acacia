//! Axis-aligned 2D rectangle (AABB) used by the Camera2D viewport, frustum
//! culling, and sprite UV rects.

use glam::Vec2;

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Rect2 {
    pub min: Vec2,
    pub max: Vec2,
}

impl Rect2 {
    pub const ZERO: Self = Self {
        min: Vec2::ZERO,
        max: Vec2::ZERO,
    };

    pub fn new(min: Vec2, max: Vec2) -> Self {
        Self { min, max }
    }

    /// Construct a rect from center + full size (width, height).
    pub fn from_center_size(center: Vec2, size: Vec2) -> Self {
        let half = size * 0.5;
        Self {
            min: center - half,
            max: center + half,
        }
    }

    /// Full width and height of the rect.
    pub fn size(&self) -> Vec2 {
        self.max - self.min
    }

    /// Geometric center of the rect.
    pub fn center(&self) -> Vec2 {
        (self.min + self.max) * 0.5
    }

    /// Width of the rect.
    pub fn width(&self) -> f32 {
        self.max.x - self.min.x
    }

    /// Height of the rect.
    pub fn height(&self) -> f32 {
        self.max.y - self.min.y
    }

    /// Test whether a point lies inside (inclusive of the min edge, exclusive
    /// of the max edge).
    pub fn contains(&self, p: Vec2) -> bool {
        p.x >= self.min.x && p.x < self.max.x && p.y >= self.min.y && p.y < self.max.y
    }

    /// Test for AABB overlap with another rect.
    pub fn intersects(&self, other: &Rect2) -> bool {
        self.min.x < other.max.x
            && self.max.x > other.min.x
            && self.min.y < other.max.y
            && self.max.y > other.min.y
    }
}

impl Default for Rect2 {
    fn default() -> Self {
        Self::ZERO
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn from_center_size_round_trips() {
        let r = Rect2::from_center_size(Vec2::new(10.0, 20.0), Vec2::new(4.0, 6.0));
        assert_eq!(r.min, Vec2::new(8.0, 17.0));
        assert_eq!(r.max, Vec2::new(12.0, 23.0));
        assert_eq!(r.center(), Vec2::new(10.0, 20.0));
        assert_eq!(r.size(), Vec2::new(4.0, 6.0));
        assert_eq!(r.width(), 4.0);
        assert_eq!(r.height(), 6.0);
    }

    #[test]
    fn contains_and_intersects() {
        let r = Rect2::new(Vec2::ZERO, Vec2::new(10.0, 10.0));
        assert!(r.contains(Vec2::new(5.0, 5.0)));
        assert!(!r.contains(Vec2::new(-1.0, 5.0)));
        assert!(!r.contains(Vec2::new(10.0, 5.0))); // exclusive max edge

        let q = Rect2::new(Vec2::new(5.0, 5.0), Vec2::new(15.0, 15.0));
        assert!(r.intersects(&q));
        let far = Rect2::new(Vec2::new(20.0, 20.0), Vec2::new(30.0, 30.0));
        assert!(!r.intersects(&far));
    }
}
