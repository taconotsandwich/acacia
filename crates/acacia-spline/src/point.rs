//! The points a spline passes through and how their tangents shape it.

use acacia_core::{Vector2, Vector3};
use serde::{Deserialize, Serialize};

use crate::path::{Knot, Vector};

/// How a spline point's tangents shape the segments on either side of it.
#[non_exhaustive]
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum SplineTangentMode {
    /// The point ignores its tangents. A segment between two linear points is a straight
    /// line, traced at an even pace; next to a curved point the handle sits on the point.
    #[default]
    Linear,
    /// The point ignores its tangents and takes smooth ones from its neighbours, the
    /// tangents of a uniform Catmull-Rom curve.
    Auto,
    /// The curve passes the point smoothly: the tangents are read on one line, each at its
    /// own length. Two that do not oppose turn to the direction halfway between them.
    Continuous,
    /// The tangents are independent, so the curve may turn sharply at the point.
    Broken,
}

impl SplineTangentMode {
    pub(crate) const fn from_u8_internal(raw: u8) -> Option<Self> {
        Some(match raw {
            0 => Self::Linear,
            1 => Self::Auto,
            2 => Self::Continuous,
            3 => Self::Broken,
            _ => return None,
        })
    }
}

/// One point of a [`Spline2D`](crate::Spline2D), in the spline's space.
///
/// The tangents are offsets from the position to the Bezier handles: `in_tangent` toward
/// the previous point, `out_tangent` toward the next. Only [`SplineTangentMode::Continuous`]
/// and [`SplineTangentMode::Broken`] points read them.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SplinePoint2D {
    pub position: Vector2,
    pub in_tangent: Vector2,
    pub out_tangent: Vector2,
    pub mode: SplineTangentMode,
}

impl SplinePoint2D {
    /// A [`SplineTangentMode::Linear`] point at `position`, without tangents.
    pub fn new(position: Vector2) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    /// This point with `position` set.
    #[must_use]
    pub fn with_position(mut self, position: Vector2) -> Self {
        self.position = position;
        self
    }

    /// This point with `in_tangent` set.
    #[must_use]
    pub fn with_in_tangent(mut self, in_tangent: Vector2) -> Self {
        self.in_tangent = in_tangent;
        self
    }

    /// This point with `out_tangent` set.
    #[must_use]
    pub fn with_out_tangent(mut self, out_tangent: Vector2) -> Self {
        self.out_tangent = out_tangent;
        self
    }

    /// This point with `mode` set.
    #[must_use]
    pub fn with_mode(mut self, mode: SplineTangentMode) -> Self {
        self.mode = mode;
        self
    }
}

/// One point of a [`Spline3D`](crate::Spline3D), in the spline's space.
///
/// The tangents work as on [`SplinePoint2D`]. `roll` turns the spline's up direction about
/// its tangent at this point, in radians; between two points it blends linearly.
#[non_exhaustive]
#[derive(Debug, Clone, Copy, PartialEq, Default, Serialize, Deserialize)]
pub struct SplinePoint3D {
    pub position: Vector3,
    pub in_tangent: Vector3,
    pub out_tangent: Vector3,
    pub mode: SplineTangentMode,
    pub roll: f32,
}

impl SplinePoint3D {
    /// A [`SplineTangentMode::Linear`] point at `position`, without tangents.
    pub fn new(position: Vector3) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }

    /// This point with `position` set.
    #[must_use]
    pub fn with_position(mut self, position: Vector3) -> Self {
        self.position = position;
        self
    }

    /// This point with `in_tangent` set.
    #[must_use]
    pub fn with_in_tangent(mut self, in_tangent: Vector3) -> Self {
        self.in_tangent = in_tangent;
        self
    }

    /// This point with `out_tangent` set.
    #[must_use]
    pub fn with_out_tangent(mut self, out_tangent: Vector3) -> Self {
        self.out_tangent = out_tangent;
        self
    }

    /// This point with `mode` set.
    #[must_use]
    pub fn with_mode(mut self, mode: SplineTangentMode) -> Self {
        self.mode = mode;
        self
    }

    /// This point with `roll` set.
    #[must_use]
    pub fn with_roll(mut self, roll: f32) -> Self {
        self.roll = roll;
        self
    }
}

impl Knot for SplinePoint2D {
    type Vector = Vector2;

    fn position(&self) -> Vector2 {
        self.position
    }

    fn in_tangent(&self) -> Vector2 {
        self.in_tangent
    }

    fn out_tangent(&self) -> Vector2 {
        self.out_tangent
    }

    fn mode(&self) -> SplineTangentMode {
        self.mode
    }

    fn is_finite(&self) -> bool {
        self.position.is_finite() && self.in_tangent.is_finite() && self.out_tangent.is_finite()
    }

    fn with_tangents(self, mode: SplineTangentMode, in_tangent: Vector2, out_tangent: Vector2) -> Self {
        Self {
            in_tangent,
            out_tangent,
            mode,
            ..self
        }
    }

    fn between(_start: &Self, _end: &Self, _u: f32, point: Self) -> Self {
        point
    }

    fn at(position: Vector2) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }
}

impl Knot for SplinePoint3D {
    type Vector = Vector3;

    fn position(&self) -> Vector3 {
        self.position
    }

    fn in_tangent(&self) -> Vector3 {
        self.in_tangent
    }

    fn out_tangent(&self) -> Vector3 {
        self.out_tangent
    }

    fn mode(&self) -> SplineTangentMode {
        self.mode
    }

    fn is_finite(&self) -> bool {
        self.position.is_finite()
            && self.in_tangent.is_finite()
            && self.out_tangent.is_finite()
            && self.roll.is_finite()
    }

    fn with_tangents(self, mode: SplineTangentMode, in_tangent: Vector3, out_tangent: Vector3) -> Self {
        Self {
            in_tangent,
            out_tangent,
            mode,
            ..self
        }
    }

    fn between(start: &Self, end: &Self, u: f32, point: Self) -> Self {
        Self {
            roll: start.roll + (end.roll - start.roll) * u,
            ..point
        }
    }

    fn at(position: Vector3) -> Self {
        Self {
            position,
            ..Self::default()
        }
    }
}

impl Vector for Vector2 {
    fn dot(self, other: Self) -> f32 {
        Vector2::dot(self, other)
    }
}

impl Vector for Vector3 {
    fn dot(self, other: Self) -> f32 {
        Vector3::dot(self, other)
    }
}
