/// Why a [`crate::Spline2D`] or [`crate::Spline3D`] refused its points.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum SplineError {
    #[error("spline point positions, tangents and rolls must be finite")]
    NonFinitePoint,
    #[error("spline exceeds the maximum supported point count")]
    TooManyPoints,
}
