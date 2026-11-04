use crate::{
    error::{TweenError, validate_time},
    tween_ease::TweenEase,
};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenCycleMode {
    #[default]
    Restart,
    Yoyo,
    Rewind,
    Incremental,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenClock {
    #[default]
    Scaled,
    Unscaled,
    Manual,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenUpdatePhase {
    #[default]
    Update,
    FixedUpdate,
    LateUpdate,
    EarlyUpdate,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenConflictPolicy {
    #[default]
    Replace,
    Reject,
    Coexist,
}

#[derive(Clone, Debug, PartialEq)]
pub struct TweenSettings {
    pub ease: TweenEase,
    pub repeat: crate::TweenRepeat,
    pub delay: f64,
    pub time_scale: f64,
    pub clock: TweenClock,
    pub update_phase: TweenUpdatePhase,
    pub conflict: TweenConflictPolicy,
}

impl Default for TweenSettings {
    fn default() -> Self {
        Self {
            ease: TweenEase::default(),
            repeat: crate::TweenRepeat::ONCE,
            delay: 0.0,
            time_scale: 1.0,
            clock: TweenClock::Scaled,
            update_phase: TweenUpdatePhase::Update,
            conflict: TweenConflictPolicy::Replace,
        }
    }
}

impl TweenSettings {
    #[inline(always)]
    pub fn validate(&self, duration: f64) -> Result<(), TweenError> {
        validate_time(self.delay)?;
        validate_time(self.time_scale)?;
        if duration.is_nan() || duration < 0.0 || (duration == 0.0 && self.repeat.legs == 0) {
            return Err(TweenError::InvalidTime);
        }
        if duration.is_finite() && self.repeat.legs != 0 {
            let total = self.delay + duration * self.repeat.legs as f64;
            if !total.is_finite()
                || self.time_scale != 0.0 && !(total / self.time_scale).is_finite()
            {
                return Err(TweenError::InvalidTime);
            }
        }
        Ok(())
    }

    pub(crate) fn total_duration(&self, duration: f64) -> f64 {
        if self.repeat.legs == 0 || self.time_scale == 0.0 {
            return f64::INFINITY;
        }
        (self.delay + duration * self.repeat.legs as f64) / self.time_scale
    }
}
