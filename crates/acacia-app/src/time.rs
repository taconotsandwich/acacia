use core::time::Duration;

use acacia_ecs::Resource;

#[cfg(all(feature = "std", target_arch = "wasm32"))]
#[derive(Clone, Copy, PartialEq, PartialOrd)]
pub(crate) struct ClockInstant(f64);

#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
pub(crate) type ClockInstant = std::time::Instant;

#[cfg(feature = "std")]
fn clock_now() -> ClockInstant {
    ClockInstant::now()
}

/// The instant `delay` from now, or `None` when the clock cannot hold it.
#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
pub(crate) fn clock_after(delay: Duration) -> Option<ClockInstant> {
    clock_now().checked_add(delay)
}

/// The instant `delay` from now, or `None` when the clock cannot hold it.
#[cfg(all(feature = "std", target_arch = "wasm32"))]
pub(crate) fn clock_after(delay: Duration) -> Option<ClockInstant> {
    let at = clock_now().0 + delay.as_secs_f64();
    at.is_finite().then_some(ClockInstant(at))
}

/// Time left until `deadline`, zero once it has passed.
#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
pub(crate) fn clock_until(deadline: ClockInstant) -> Duration {
    deadline.saturating_duration_since(clock_now())
}

/// Time left until `deadline`, zero once it has passed.
#[cfg(all(feature = "std", target_arch = "wasm32"))]
pub(crate) fn clock_until(deadline: ClockInstant) -> Duration {
    Duration::from_secs_f64((deadline.0 - clock_now().0).max(0.0))
}

#[cfg(all(feature = "std", not(target_arch = "wasm32")))]
fn seconds_since(now: ClockInstant, earlier: ClockInstant) -> f64 {
    now.duration_since(earlier).as_secs_f64()
}

#[cfg(all(feature = "std", target_arch = "wasm32"))]
fn seconds_since(now: ClockInstant, earlier: ClockInstant) -> f64 {
    (now.0 - earlier.0).max(0.0)
}

#[cfg(all(feature = "std", target_arch = "wasm32"))]
impl ClockInstant {
    fn now() -> Self {
        let window = web_sys::window().expect("browser window is unavailable for Acacia time");
        let performance = window
            .performance()
            .expect("browser performance clock is unavailable for Acacia time");
        Self(performance.now() / 1_000.0)
    }
}

#[cfg(feature = "std")]
struct Clock {
    first: ClockInstant,
    last: ClockInstant,
}

#[cfg(feature = "std")]
impl Clock {
    fn start() -> Self {
        let now = clock_now();
        Self {
            first: now,
            last: now,
        }
    }

    fn touch(&mut self) {
        self.last = clock_now();
    }

    fn update_now(&mut self) -> (f32, f64) {
        let now = clock_now();
        let delta_secs = seconds_since(now, self.last) as f32;
        let total_secs = seconds_since(now, self.first);
        self.last = now;
        (delta_secs, total_secs)
    }
}

#[cfg(not(feature = "std"))]
struct Clock;

#[cfg(not(feature = "std"))]
impl Clock {
    fn start() -> Self {
        Self
    }

    fn touch(&mut self) {}
}

pub struct Time {
    delta_secs: f32,
    total_secs: f64,
    frame_count: u64,
    clock: Clock,
    updated_before_schedule: bool,
}

impl Time {
    pub fn new() -> Self {
        Self {
            delta_secs: 0.0,
            total_secs: 0.0,
            frame_count: 0,
            clock: Clock::start(),
            updated_before_schedule: false,
        }
    }

    pub fn advance_before_schedule(&mut self, delta: Duration) {
        self.delta_secs = delta.as_secs_f32();
        self.total_secs += delta.as_secs_f64();
        self.frame_count += 1;
        self.clock.touch();
        self.updated_before_schedule = true;
    }

    pub fn advance_seconds_before_schedule(&mut self, delta_secs: f32) {
        self.delta_secs = delta_secs;
        self.total_secs += f64::from(delta_secs);
        self.frame_count += 1;
        self.clock.touch();
        self.updated_before_schedule = true;
    }

    pub fn delta_secs(&self) -> f32 {
        self.delta_secs
    }

    pub fn total_secs(&self) -> f64 {
        self.total_secs
    }

    pub fn frame_count(&self) -> u64 {
        self.frame_count
    }
}

#[cfg(feature = "std")]
impl Time {
    pub fn update(&mut self) {
        self.update_now();
        self.updated_before_schedule = false;
    }

    pub fn update_before_schedule(&mut self) {
        self.update_now();
        self.updated_before_schedule = true;
    }

    /// Update time before a schedule runs.
    ///
    /// Without the `std` feature time only advances through
    /// `advance_before_schedule`/`advance_seconds_before_schedule`.
    pub fn update_for_schedule(&mut self) {
        if self.updated_before_schedule {
            self.updated_before_schedule = false;
            return;
        }

        self.update_now();
    }

    fn update_now(&mut self) {
        (self.delta_secs, self.total_secs) = self.clock.update_now();
        self.frame_count += 1;
    }
}

#[cfg(not(feature = "std"))]
impl Time {
    /// Update time before a schedule runs.
    ///
    /// Without the `std` feature time only advances through
    /// `advance_before_schedule`/`advance_seconds_before_schedule`.
    pub fn update_for_schedule(&mut self) {
        if self.updated_before_schedule {
            self.updated_before_schedule = false;
            return;
        }

        self.delta_secs = 0.0;
    }
}

impl Default for Time {
    fn default() -> Self {
        Self::new()
    }
}

impl Resource for Time {}

#[cfg(test)]
#[path = "tests/time/mod.rs"]
mod tests;
