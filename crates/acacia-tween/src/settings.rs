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
    /// Directional legs for every cycle mode; zero means infinite.
    pub cycles: u64,
    pub cycle_mode: TweenCycleMode,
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
            cycles: 1,
            cycle_mode: TweenCycleMode::Restart,
            delay: 0.0,
            time_scale: 1.0,
            clock: TweenClock::Scaled,
            update_phase: TweenUpdatePhase::Update,
            conflict: TweenConflictPolicy::Replace,
        }
    }
}

impl TweenSettings {
    pub fn validate(&self, duration: f64) -> Result<(), TweenError> {
        validate_time(self.delay)?;
        validate_time(self.time_scale)?;
        if duration.is_nan() || duration < 0.0 || (duration == 0.0 && self.cycles == 0) {
            return Err(TweenError::InvalidTime);
        }
        if duration.is_finite() && self.cycles != 0 {
            let total = self.delay + duration * self.cycles as f64;
            if !total.is_finite()
                || self.time_scale != 0.0 && !(total / self.time_scale).is_finite()
            {
                return Err(TweenError::InvalidTime);
            }
        }
        Ok(())
    }

    pub(crate) fn total_duration(&self, duration: f64) -> f64 {
        if self.cycles == 0 || self.time_scale == 0.0 {
            return f64::INFINITY;
        }
        (self.delay + duration * self.cycles as f64) / self.time_scale
    }
}
