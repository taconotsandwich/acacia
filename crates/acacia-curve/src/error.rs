/// Errors returned when constructing or strictly evaluating an easing curve or keyed [`crate::Curve`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum CurveError {
    #[error("curve time must be finite")]
    NonFiniteTime,
    #[error("curve parameter or value must be finite")]
    NonFiniteValue,
    #[error("cubic-bezier x coordinates must lie in [0, 1]")]
    InvalidBezierX,
    #[error("step count must be positive (at least 2 for jump-none)")]
    InvalidStepCount,
    #[error("back ease overshoot must be non-negative")]
    NegativeOvershoot,
    #[error("elastic ease amplitude must be positive")]
    InvalidAmplitude,
    #[error("elastic ease period must be positive")]
    InvalidPeriod,
    #[error("invalid ease wire representation")]
    InvalidWireTag,
    #[error("curve must contain at least two keys")]
    EmptyKeys,
    #[error("curve exceeds maximum supported key count")]
    TooManyKeys,
    #[error("normalized curve keys must start at 0.0 and end at 1.0")]
    InvalidEndpoints,
    #[error("two curve keys share one time")]
    DuplicateTime,
    #[error("cubic Hermite segment extrema overflow f32 range")]
    HermiteOverflow,
    #[error("curve key weights must lie in [0, 1]")]
    InvalidWeight,
}
