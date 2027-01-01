//! What a Terrain2D draws at each point of its spline, kept beside the spline.

use acacia_spline::{Spline2D, SplineData};
use serde::{Deserialize, Serialize};

use super::Terrain2DError;

/// How a Terrain2D draws one point of its spline. A terrain keeps one style per
/// spline point, in a [`SplineData`] beside the spline.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[non_exhaustive]
pub struct ShapePointStyle {
    /// Edge thickness scale at this point, `>= 0`.
    pub height: f32,
    /// Sprite index within the angle range of the segment this point starts.
    pub sprite_variant: i32,
    /// Whether a corner sprite may replace the joint at this point.
    pub corner: bool,
}

impl Default for ShapePointStyle {
    fn default() -> Self {
        Self {
            height: 1.0,
            sprite_variant: 0,
            corner: true,
        }
    }
}

impl ShapePointStyle {
    pub fn with_height(mut self, height: f32) -> Self {
        self.height = height;
        self
    }

    pub fn with_sprite_variant(mut self, sprite_variant: i32) -> Self {
        self.sprite_variant = sprite_variant;
        self
    }

    pub fn with_corner(mut self, corner: bool) -> Self {
        self.corner = corner;
        self
    }

    /// Refuses a height that is not finite or is negative.
    pub(crate) fn validate(&self) -> Result<(), Terrain2DError> {
        if !self.height.is_finite() || self.height < 0.0 {
            return Err(Terrain2DError::PointHeight);
        }
        Ok(())
    }

    /// The style of a point inserted at parameter `u` of the segment from `start` to
    /// `end`: the height blends between theirs, the sprite variant stays the segment
    /// start's so the split segment keeps its sprites, and the new joint may take a
    /// corner.
    pub(crate) fn between(start: &Self, end: &Self, u: f32) -> Self {
        Self {
            height: start.height + (end.height - start.height) * u,
            sprite_variant: start.sprite_variant,
            corner: true,
        }
    }
}

/// A Terrain2D's spline and the style of each of its points, the same length.
#[derive(Debug, Clone, PartialEq)]
pub(crate) struct ShapeSpline {
    pub spline: Spline2D,
    pub styles: SplineData<ShapePointStyle>,
}

impl Default for ShapeSpline {
    /// A closed spline without points: a terrain is a closed shape unless it opts out.
    fn default() -> Self {
        Self {
            spline: Spline2D::default().with_closed(true),
            styles: SplineData::default(),
        }
    }
}

impl ShapeSpline {
    /// Refuses styles that do not number the spline's points, or an invalid style.
    pub fn validate(&self) -> Result<(), Terrain2DError> {
        if self.styles.len() != self.spline.points().len() {
            return Err(Terrain2DError::PointStyleCount);
        }
        self.styles.values().iter().try_for_each(ShapePointStyle::validate)
    }
}
