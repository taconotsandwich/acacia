use crate::{TweenCycleMode, TweenError};

/// Explicit repetition units. Yoyo and rewind count complete round trips.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TweenRepeat {
    pub(crate) legs: u64,
    pub(crate) mode: TweenCycleMode,
}

impl Default for TweenRepeat {
    fn default() -> Self {
        Self::ONCE
    }
}

impl TweenRepeat {
    pub const ONCE: Self = Self {
        legs: 1,
        mode: TweenCycleMode::Restart,
    };

    pub fn restart(iterations: u32) -> Result<Self, TweenError> {
        Self::count(iterations, TweenCycleMode::Restart)
    }
    pub fn yoyo(round_trips: u32) -> Result<Self, TweenError> {
        Self::count(round_trips, TweenCycleMode::Yoyo)
    }
    pub fn rewind(round_trips: u32) -> Result<Self, TweenError> {
        Self::count(round_trips, TweenCycleMode::Rewind)
    }
    pub fn incremental(iterations: u32) -> Result<Self, TweenError> {
        Self::count(iterations, TweenCycleMode::Incremental)
    }
    pub const fn forever(mode: TweenCycleMode) -> Self {
        Self { legs: 0, mode }
    }

    fn count(count: u32, mode: TweenCycleMode) -> Result<Self, TweenError> {
        if count == 0 {
            return Err(TweenError::InvalidValue);
        }
        let legs = u64::from(count)
            * if matches!(mode, TweenCycleMode::Yoyo | TweenCycleMode::Rewind) {
                2
            } else {
                1
            };
        Ok(Self { legs, mode })
    }

    #[cfg(feature = "ffi")]
    pub(crate) fn from_legs(legs: u64, mode: TweenCycleMode) -> Result<Self, TweenError> {
        if legs == 0 {
            return Ok(Self::forever(mode));
        }
        let unit = if matches!(mode, TweenCycleMode::Yoyo | TweenCycleMode::Rewind) {
            2
        } else {
            1
        };
        if !legs.is_multiple_of(unit) {
            return Err(TweenError::InvalidValue);
        }
        let count = u32::try_from(legs / unit).map_err(|_| TweenError::InvalidValue)?;
        Self::count(count, mode)
    }
}
