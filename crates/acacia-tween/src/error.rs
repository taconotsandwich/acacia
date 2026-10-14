#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub enum TweenError {
    InvalidTime,
    InvalidValue,
    TypeMismatch,
    InvalidComposition,
    MissingBinding,
    CapacityExceeded,
    InvalidHandle,
    ConflictingTarget,
    SessionResetInProgress,
    InitializationMismatch,
}

impl core::fmt::Display for TweenError {
    fn fmt(&self, formatter: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        formatter.write_str(match self {
            Self::InvalidTime => "tween time must be finite and nonnegative",
            Self::InvalidValue => "tween value must be finite; a quaternion must be nonzero",
            Self::TypeMismatch => "tween value type does not match its target",
            Self::InvalidComposition => "invalid tween composition",
            Self::MissingBinding => "tween binding could not be resolved",
            Self::CapacityExceeded => "tween capacity exhausted",
            Self::InvalidHandle => "tween handle is stale or invalid",
            Self::SessionResetInProgress => "tween creation is unavailable during session reset",
            Self::InitializationMismatch => {
                "tween runtime is already initialized with different capacities"
            }
            Self::ConflictingTarget => "another playback owns overlapping target fields",
        })
    }
}

impl std::error::Error for TweenError {}

pub(crate) fn validate_time(value: f64) -> Result<(), TweenError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(TweenError::InvalidTime)
    }
}
