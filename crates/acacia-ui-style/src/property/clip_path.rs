use serde::{Deserialize, Serialize};

use super::{BackgroundPosition, Corners, LengthPercentage, Sides};

/// How far a `circle()` or `ellipse()` reaches along one axis.
///
/// The two keywords are the reason a shape can be written without measuring
/// the box: they name a distance from the shape's centre to the box rather
/// than a length, so the same rule fits every box it lands on.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
pub enum ShapeRadius {
    ClosestSide,
    FarthestSide,
    Length(LengthPercentage),
}

impl Default for ShapeRadius {
    fn default() -> Self {
        Self::ClosestSide
    }
}

/// Which side of a `polygon()`'s edges counts as inside.
///
/// A polygon that never crosses itself encloses the same points either way;
/// the rules part company on a star or a figure of eight, where `EvenOdd`
/// leaves the middle out and `NonZero` keeps it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
pub enum FillRule {
    #[default]
    NonZero,
    EvenOdd,
}

/// CSS `clip-path`: the shape a box and everything inside it is cut to.
///
/// A clip path takes nothing out of the layout: the box keeps the size and
/// position it was given, and only the ink is cut. Percentages resolve against
/// the box being clipped, so the same shape follows the box as it resizes.
#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
pub enum ClipPath {
    /// Cut nothing.
    #[default]
    None,
    /// A rectangle inset from each edge of the box, with optional rounded
    /// corners. This is the shape a scissor already expresses when the corners
    /// are square.
    Inset {
        insets: Sides<LengthPercentage>,
        radii: Corners<[LengthPercentage; 2]>,
    },
    Circle {
        radius: ShapeRadius,
        at: BackgroundPosition,
    },
    Ellipse {
        radii: [ShapeRadius; 2],
        at: BackgroundPosition,
    },
    Polygon {
        rule: FillRule,
        points: Vec<[LengthPercentage; 2]>,
    },
}

impl ClipPath {
    /// Whether this cuts nothing, so the box needs no clip of its own.
    pub fn is_none(&self) -> bool {
        matches!(self, Self::None)
    }
}
