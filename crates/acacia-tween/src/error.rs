#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[repr(u8)]
#[non_exhaustive]
pub enum TweenError {
    #[error("tween time must be finite and nonnegative")]
    InvalidTime,
    #[error("tween value must be finite; a quaternion must be nonzero")]
    InvalidValue,
    #[error("tween value type does not match its target")]
    TypeMismatch,
    #[error("invalid tween composition")]
    InvalidComposition,
    #[error("tween binding could not be resolved")]
    MissingBinding,
    #[error("tween capacity exhausted")]
    CapacityExceeded,
    #[error("tween handle is stale or invalid")]
    InvalidHandle,
    #[error("another playback owns overlapping target fields")]
    ConflictingTarget,
    #[error("tween creation is unavailable during session reset")]
    SessionResetInProgress,
    #[error("tween runtime is already initialized with different capacities")]
    InitializationMismatch,
    #[error("tween capacities need more memory than could be allocated")]
    Allocation,
}

pub fn validate_time(value: f64) -> Result<(), TweenError> {
    if value.is_finite() && value >= 0.0 {
        Ok(())
    } else {
        Err(TweenError::InvalidTime)
    }
}
