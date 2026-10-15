//! Trail sampling cadence, shared by the CPU and GPU backends.

use super::TRAIL_SAMPLES;

/// How one step moves a trail's history: how many samples shift in and
/// where the newest due sample fell. Shared by both backends so they take
/// trail samples at the same moments.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct TrailTick {
    /// The step's sanitized delta time.
    pub dt: f32,
    /// Samples shifted in this step (at most `TRAIL_SAMPLES - 1`).
    pub shift: u32,
    /// Seconds before now the newest due sample fell.
    pub residual: f32,
    /// Whether samples are taken on a timer (`interval > 0`), rather than
    /// one per step.
    pub timed: bool,
}

impl TrailTick {
    /// Advance `clock` (seconds since the history last shifted) by `dt` for
    /// samples every `interval` seconds. A non-positive or non-finite
    /// `interval` shifts once per step.
    pub(crate) fn advance(clock: &mut f32, dt: f32, interval: f32) -> Self {
        let dt = if dt.is_finite() { dt.max(0.0) } else { 0.0 };
        let timed = interval > 0.0 && interval.is_finite();
        let shift = if timed {
            *clock += dt;
            let due = (*clock / interval).floor();
            *clock -= due * interval;
            (due as usize).min(TRAIL_SAMPLES - 1) as u32
        } else {
            1
        };
        Self {
            dt,
            shift,
            residual: *clock,
            timed,
        }
    }
}
