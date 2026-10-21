//! The control points of a 2D shape: a chain of cubic Bezier segments.

use glam::Vec2;
use serde::{Deserialize, Serialize};

/// How a point's two tangents relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum ShapeTangentMode {
    /// The point ignores its tangents: both sides meet it in a straight line.
    #[default]
    Linear,
    /// The tangents stay opposite each other; editing one mirrors the other.
    Continuous,
    /// The tangents are independent, so the point can be a sharp joint.
    Broken,
}

/// One control point of a Terrain2D shape, in the shape's local space.
///
/// Segment `i` runs from point `i` to point `i + 1` (a closed shape wraps
/// around): the cubic Bezier `p_i, p_i + right_i, p_{i+1} + left_{i+1},
/// p_{i+1}`. A [`ShapeTangentMode::Linear`] point uses its own position as
/// both control points, so its tangents have no effect.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub struct ShapePoint {
    pub position: Vec2,
    /// Offset of the incoming control point, toward the previous point.
    pub left_tangent: Vec2,
    /// Offset of the outgoing control point, toward the next point.
    pub right_tangent: Vec2,
    pub mode: ShapeTangentMode,
    /// Edge thickness scale at this point, `>= 0`.
    pub height: f32,
    /// Sprite index within the angle range of the segment this point starts.
    pub sprite_variant: i32,
    /// Whether a corner sprite may replace the joint at this point.
    pub corner: bool,
}

impl Default for ShapePoint {
    fn default() -> Self {
        Self {
            position: Vec2::ZERO,
            left_tangent: Vec2::ZERO,
            right_tangent: Vec2::ZERO,
            mode: ShapeTangentMode::Linear,
            height: 1.0,
            sprite_variant: 0,
            corner: true,
        }
    }
}

/// Why a [`ShapePoint`] was refused.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
pub enum ShapePointError {
    #[error("shape point values must be finite")]
    NonFinite,
    #[error("shape point height must be non-negative")]
    NegativeHeight,
}

impl ShapePoint {
    /// A linear point at `position` with the default height and corner flag.
    pub fn linear(position: Vec2) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    /// A point whose tangents shape the curve, in the given mode.
    pub fn curved(
        position: Vec2,
        left_tangent: Vec2,
        right_tangent: Vec2,
        mode: ShapeTangentMode,
    ) -> Self {
        Self {
            position,
            left_tangent,
            right_tangent,
            mode,
            ..Self::default()
        }
    }

    /// Checks the values the shape API refuses: non-finite numbers and a
    /// negative height.
    pub fn validate(&self) -> Result<(), ShapePointError> {
        let finite = self.position.is_finite()
            && self.left_tangent.is_finite()
            && self.right_tangent.is_finite()
            && self.height.is_finite();
        if !finite {
            return Err(ShapePointError::NonFinite);
        }
        if self.height < 0.0 {
            return Err(ShapePointError::NegativeHeight);
        }
        Ok(())
    }

    /// The outgoing control point of the segment this point starts.
    pub(crate) fn out_control(&self) -> Vec2 {
        match self.mode {
            ShapeTangentMode::Linear => self.position,
            _ => self.position + self.right_tangent,
        }
    }

    /// The incoming control point of the segment this point ends.
    pub(crate) fn in_control(&self) -> Vec2 {
        match self.mode {
            ShapeTangentMode::Linear => self.position,
            _ => self.position + self.left_tangent,
        }
    }

    /// The same point traversed in the opposite direction: its tangents
    /// swap sides.
    pub(crate) fn reversed(&self) -> Self {
        Self {
            left_tangent: self.right_tangent,
            right_tangent: self.left_tangent,
            ..*self
        }
    }
}

/// The fewest points a shape needs to draw anything: three for a closed
/// shape, two for an open one.
pub fn minimum_point_count(open_ended: bool) -> usize {
    if open_ended {
        2
    } else {
        3
    }
}

/// The number of segments the points form; zero when there are too few
/// points to draw.
pub fn segment_count(point_count: usize, open_ended: bool) -> usize {
    if point_count < minimum_point_count(open_ended) {
        0
    } else if open_ended {
        point_count - 1
    } else {
        point_count
    }
}
