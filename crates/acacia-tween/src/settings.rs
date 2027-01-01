use acacia_core::{ClockId, ClockIdError};
use acacia_curve::{Curve, Ease};

use crate::error::{TweenError, validate_time};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum TweenCycleMode {
    #[default]
    Restart,
    Yoyo,
    Rewind,
    Incremental,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum TweenClock {
    /// Driven by a named clock in `acacia_app::Time` (`ClockId::GAME` by default).
    Clock(ClockId),
    /// Driven only by explicit `advance` calls.
    Manual,
}

impl TweenClock {
    /// Default scaled gameplay clock (`"game"`).
    pub const GAME: Self = Self::Clock(ClockId::GAME);

    /// Unscaled real-time clock (`"real"`).
    pub const REAL: Self = Self::Clock(ClockId::REAL);

    /// The clock called `name`: a clock of `acacia_app::Time`, or [`Self::Manual`] for
    /// `"manual"`.
    pub fn named(name: impl AsRef<str>) -> Result<Self, ClockIdError> {
        match name.as_ref() {
            "manual" => Ok(Self::Manual),
            name => ClockId::new(name).map(Self::Clock),
        }
    }

    /// Return the engine `ClockId` driving this tween clock, or `None` for [`Self::Manual`].
    pub const fn clock_id(self) -> Option<ClockId> {
        match self {
            Self::Clock(id) => Some(id),
            Self::Manual => None,
        }
    }

    /// Encode built-in clocks cleanly for ABI / legacy wire tables.
    pub(crate) fn wire_code(self) -> Option<u8> {
        match self {
            Self::Clock(id) if id.is_game() => Some(0),
            Self::Clock(id) if id.is_real() => Some(1),
            Self::Manual => Some(2),
            Self::Clock(_) => None,
        }
    }
}

impl Default for TweenClock {
    fn default() -> Self {
        Self::GAME
    }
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
    pub ease: Ease,
    /// Optional normalized `[0, 1]` scalar curve that overrides [`Self::ease`] when set.
    pub curve: Option<Curve<f32>>,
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
            ease: Ease::Linear,
            curve: None,
            repeat: crate::TweenRepeat::ONCE,
            delay: 0.0,
            time_scale: 1.0,
            clock: TweenClock::GAME,
            update_phase: TweenUpdatePhase::Update,
            conflict: TweenConflictPolicy::Replace,
        }
    }
}

impl TweenSettings {
    /// Sample this tween's configured ease or normalized override curve at progress `t`.
    #[inline(always)]
    pub fn evaluate(&self, t: f32) -> f32 {
        match &self.curve {
            Some(curve) => curve.sample(t),
            None => self.ease.evaluate(t),
        }
    }

    #[inline(always)]
    pub(crate) fn validate(&self, duration: f64) -> Result<(), TweenError> {
        validate_time(self.delay)?;
        validate_time(self.time_scale)?;
        if let Some(curve) = &self.curve {
            acacia_curve::engine::curve_validate_normalized(curve).map_err(|_| TweenError::InvalidValue)?;
        }
        if duration.is_nan() || duration < 0.0 || (duration == 0.0 && self.repeat.legs == 0) {
            return Err(TweenError::InvalidTime);
        }
        if duration.is_finite() && self.repeat.legs != 0 {
            let total = self.delay + duration * self.repeat.legs as f64;
            if !total.is_finite() || self.time_scale != 0.0 && !(total / self.time_scale).is_finite() {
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
