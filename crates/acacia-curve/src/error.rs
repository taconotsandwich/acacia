use core::fmt;

/// Errors returned when constructing or strictly evaluating an easing curve or keyed [`crate::Curve`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CurveError {
    NonFiniteTime,
    NonFiniteValue,
    InvalidBezierX,
    InvalidStepCount,
    NegativeOvershoot,
    InvalidAmplitude,
    InvalidPeriod,
    InvalidWireTag,
    EmptyKeys,
    TooManyKeys,
    InvalidEndpoints,
    UnsortedTime,
    HermiteOverflow,
}

impl fmt::Display for CurveError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NonFiniteTime => f.write_str("curve time must be finite"),
            Self::NonFiniteValue => f.write_str("curve parameter or value must be finite"),
            Self::InvalidBezierX => f.write_str("cubic-bezier x coordinates must lie in [0, 1]"),
            Self::InvalidStepCount => f.write_str("step count must be positive (at least 2 for jump-none)"),
            Self::NegativeOvershoot => f.write_str("back ease overshoot must be non-negative"),
            Self::InvalidAmplitude => f.write_str("elastic ease amplitude must be positive"),
            Self::InvalidPeriod => f.write_str("elastic ease period must be positive"),
            Self::InvalidWireTag => f.write_str("invalid ease wire representation"),
            Self::EmptyKeys => f.write_str("curve must contain at least two keys"),
            Self::TooManyKeys => f.write_str("curve exceeds maximum supported key count"),
            Self::InvalidEndpoints => f.write_str("normalized curve keys must start at 0.0 and end at 1.0"),
            Self::UnsortedTime => f.write_str("curve key times must be strictly increasing"),
            Self::HermiteOverflow => f.write_str("cubic Hermite segment extrema overflow f32 range"),
        }
    }
}

impl core::error::Error for CurveError {}
