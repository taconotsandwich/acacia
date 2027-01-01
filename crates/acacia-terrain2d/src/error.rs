//! Why a `Terrain2D` call is refused.

use acacia_spline::SplineError;

/// Why a [`Terrain2D`](crate::Terrain2D) call was refused; a refused write leaves the
/// terrain as it was. C# `Terrain2DError` lists the same reasons in the same order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum Terrain2DError {
    #[error(transparent)]
    Spline(#[from] SplineError),
    #[error("shape point height must be finite and non-negative")]
    PointHeight,
    #[error("shape point styles must number the spline's points")]
    PointStyleCount,
    #[error("shape point index is out of range")]
    PointIndex,
    #[error("shape detail must be in 1..=64")]
    Detail,
    #[error("corner angle threshold must be finite and in 0..=PI radians")]
    CornerAngle,
    #[error("fill pixels per unit must be finite and positive")]
    FillPixelsPerUnit,
    #[error("collider offset and split fraction must be finite")]
    NonFinite,
}

impl Terrain2DError {
    /// The place of the error in C# `Terrain2DError`.
    pub(crate) const fn code(&self) -> u8 {
        match self {
            Self::Spline(_) => 0,
            Self::PointHeight => 1,
            Self::PointStyleCount => 2,
            Self::PointIndex => 3,
            Self::Detail => 4,
            Self::CornerAngle => 5,
            Self::FillPixelsPerUnit => 6,
            Self::NonFinite => 7,
        }
    }
}
