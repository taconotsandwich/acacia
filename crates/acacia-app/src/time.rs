use alloc::vec;
use alloc::vec::Vec;
use core::time::Duration;

pub use acacia_core::{ClockId, ClockIdError};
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
    last: ClockInstant,
}

#[cfg(feature = "std")]
impl Clock {
    fn start() -> Self {
        let now = clock_now();
        Self { last: now }
    }

    fn touch(&mut self) {
        self.last = clock_now();
    }

    fn update_now(&mut self) -> f64 {
        let now = clock_now();
        let delta_secs = seconds_since(now, self.last);
        self.last = now;
        delta_secs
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

/// Runtime state of a single clock in [`Time`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ClockState {
    pub scale: f32,
    pub paused: bool,
    pub delta_secs: f32,
    pub elapsed_secs: f64,
}

impl ClockState {
    fn step(&mut self, raw_delta_f32: f32, raw_delta_f64: f64) {
        if self.paused {
            self.delta_secs = 0.0;
            return;
        }
        if self.scale == 1.0 {
            self.delta_secs = raw_delta_f32;
            self.elapsed_secs += raw_delta_f64;
        } else {
            self.delta_secs = raw_delta_f32 * self.scale;
            self.elapsed_secs += raw_delta_f64 * f64::from(self.scale);
        }
    }

    #[cfg(not(feature = "std"))]
    fn zero_delta(&mut self) {
        self.delta_secs = 0.0;
    }
}

impl Default for ClockState {
    fn default() -> Self {
        Self {
            scale: 1.0,
            paused: false,
            delta_secs: 0.0,
            elapsed_secs: 0.0,
        }
    }
}

/// Errors returned by clock-table mutations on [`Time`].
#[derive(Clone, Copy, Debug, PartialEq, thiserror::Error)]
pub enum ClockError {
    #[error("clock '{0}' already exists")]
    AlreadyExists(ClockId),
    #[error("clock '{0}' does not exist")]
    NotFound(ClockId),
    #[error("built-in clock '{0}' cannot be scaled or paused")]
    ImmutableClock(ClockId),
    #[error("built-in clock '{0}' cannot be removed")]
    CannotRemoveBuiltin(ClockId),
    #[error("clock scale {0} must be finite and non-negative")]
    InvalidScale(f32),
}

const GAME_INDEX: usize = 0;
const REAL_INDEX: usize = 1;

/// Engine-side state behind [`Time`], reached cross-crate through `acacia_app::engine::TimeState`.
pub struct TimeState {
    clocks: Vec<(ClockId, ClockState)>,
    frame_count: u64,
    fixed_delta_secs: f32,
    fixed_tick_count: u64,
    fixed_elapsed_secs: f64,
    clock: Clock,
    updated_before_schedule: bool,
}

impl TimeState {
    pub fn new() -> Self {
        Self {
            clocks: vec![
                (ClockId::GAME, ClockState::default()),
                (ClockId::REAL, ClockState::default()),
            ],
            frame_count: 0,
            fixed_delta_secs: acacia_ecs::DEFAULT_FIXED_DELTA_SECS,
            fixed_tick_count: 0,
            fixed_elapsed_secs: 0.0,
            clock: Clock::start(),
            updated_before_schedule: false,
        }
    }

    pub fn of(time: &Time) -> &Self {
        &time.state
    }

    pub fn of_mut(time: &mut Time) -> &mut Self {
        &mut time.state
    }

    pub fn into_time(self) -> Time {
        Time { state: self }
    }

    pub fn advance_before_schedule(&mut self, delta: Duration) {
        self.apply_raw_delta(delta.as_secs_f32(), delta.as_secs_f64());
        self.frame_count += 1;
        self.clock.touch();
        self.updated_before_schedule = true;
    }

    pub fn advance_seconds_before_schedule(&mut self, delta_secs: f32) {
        assert!(
            delta_secs.is_finite() && delta_secs >= 0.0,
            "frame delta must be finite and non-negative, got {delta_secs}"
        );
        self.apply_raw_delta(delta_secs, f64::from(delta_secs));
        self.frame_count += 1;
        self.clock.touch();
        self.updated_before_schedule = true;
    }

    pub fn set_fixed_delta_secs(&mut self, fixed_delta_secs: f32) {
        self.fixed_delta_secs = fixed_delta_secs;
    }

    pub fn advance_fixed_tick(&mut self, fixed_delta_secs: f32, tick_count: Option<u64>) {
        assert!(
            fixed_delta_secs.is_finite() && fixed_delta_secs > 0.0,
            "fixed timestep must be finite and positive"
        );
        self.fixed_delta_secs = fixed_delta_secs;
        self.fixed_tick_count = tick_count.unwrap_or_else(|| {
            self.fixed_tick_count
                .checked_add(1)
                .expect("fixed simulation tick exhausted")
        });
        self.fixed_elapsed_secs += f64::from(fixed_delta_secs);
    }

    pub fn set_delta_secs(&mut self, delta_secs: f32) {
        self.clocks[GAME_INDEX].1.delta_secs = delta_secs;
    }

    pub fn set_total_secs(&mut self, total_secs: f64) {
        self.clocks[GAME_INDEX].1.elapsed_secs = total_secs;
    }

    pub fn set_unscaled_delta_secs(&mut self, delta_secs: f32) {
        self.clocks[REAL_INDEX].1.delta_secs = delta_secs;
    }

    pub fn set_unscaled_total_secs(&mut self, total_secs: f64) {
        self.clocks[REAL_INDEX].1.elapsed_secs = total_secs;
    }

    pub fn set_frame_count(&mut self, frame_count: u64) {
        self.frame_count = frame_count;
    }

    pub fn set_fixed_tick_count(&mut self, fixed_tick_count: u64) {
        self.fixed_tick_count = fixed_tick_count;
    }

    pub fn set_fixed_elapsed_secs(&mut self, fixed_elapsed_secs: f64) {
        self.fixed_elapsed_secs = fixed_elapsed_secs;
    }

    /// Seconds `clock` advances during one fixed step of `fixed_delta_secs`,
    /// or `None` for a clock [`Time`] does not hold.
    ///
    /// A fixed step is game time, and the game clock runs at its scale times
    /// real time. So the real clock advances by the step over that scale, and
    /// a custom clock by that times its own scale. A paused clock, or one at
    /// scale zero, does not advance. A step taken while the game clock is
    /// paused or stopped, which only a caller stepping by hand does, stands
    /// for `fixed_delta_secs` real seconds.
    ///
    /// The step is the caller's, read from `acacia_ecs::FixedTimestep` like
    /// the schedule that runs the fixed pass reads it; the fixed delta this
    /// state keeps for scripts is not consulted.
    pub fn fixed_step_secs(&self, clock: ClockId, fixed_delta_secs: f32) -> Option<f64> {
        let fixed = f64::from(fixed_delta_secs);
        let game = self.clocks[GAME_INDEX].1;
        let game_runs = !game.paused && game.scale > 0.0;
        if clock.is_game() {
            return Some(if game_runs { fixed } else { 0.0 });
        }
        let real = if game_runs {
            fixed / f64::from(game.scale)
        } else {
            fixed
        };
        if clock.is_real() {
            return Some(real);
        }
        self.clocks[2..]
            .iter()
            .find(|(existing, _)| *existing == clock)
            .map(|(_, state)| {
                if state.paused {
                    0.0
                } else {
                    real * f64::from(state.scale)
                }
            })
    }

    fn apply_raw_delta(&mut self, raw_delta_f32: f32, raw_delta_f64: f64) {
        // Real clock invariant: always unpaused at 1.0x scale.
        self.clocks[REAL_INDEX].1.scale = 1.0;
        self.clocks[REAL_INDEX].1.paused = false;
        self.clocks[REAL_INDEX].1.delta_secs = raw_delta_f32;
        self.clocks[REAL_INDEX].1.elapsed_secs += raw_delta_f64;

        self.clocks[GAME_INDEX].1.step(raw_delta_f32, raw_delta_f64);
        for (_, state) in &mut self.clocks[2..] {
            state.step(raw_delta_f32, raw_delta_f64);
        }
    }

    #[cfg(not(feature = "std"))]
    fn zero_deltas(&mut self) {
        for (_, state) in &mut self.clocks {
            state.zero_delta();
        }
    }
}

#[cfg(feature = "std")]
impl TimeState {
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
        let raw_delta_f64 = self.clock.update_now();
        self.apply_raw_delta(raw_delta_f64 as f32, raw_delta_f64);
        self.frame_count += 1;
    }
}

#[cfg(not(feature = "std"))]
impl TimeState {
    /// Update time before a schedule runs.
    ///
    /// Without the `std` feature time only advances through
    /// `advance_before_schedule`/`advance_seconds_before_schedule`.
    pub fn update_for_schedule(&mut self) {
        if self.updated_before_schedule {
            self.updated_before_schedule = false;
            return;
        }

        self.zero_deltas();
    }
}

impl Default for TimeState {
    fn default() -> Self {
        Self::new()
    }
}

pub struct Time {
    pub(crate) state: TimeState,
}

impl Time {
    pub fn new() -> Self {
        Self {
            state: TimeState::new(),
        }
    }

    pub fn delta_secs(&self) -> f32 {
        self.game().delta_secs
    }

    pub fn total_secs(&self) -> f64 {
        self.game().elapsed_secs
    }

    pub fn unscaled_delta_secs(&self) -> f32 {
        self.real().delta_secs
    }

    pub fn unscaled_total_secs(&self) -> f64 {
        self.real().elapsed_secs
    }

    pub fn fixed_delta_time(&self) -> f32 {
        self.state.fixed_delta_secs
    }

    pub fn frame_count(&self) -> u64 {
        self.state.frame_count
    }

    pub fn fixed_tick_count(&self) -> u64 {
        self.state.fixed_tick_count
    }

    pub fn fixed_elapsed_time(&self) -> f64 {
        self.state.fixed_elapsed_secs
    }

    /// Snapshot of the built-in `"game"` clock.
    pub fn game(&self) -> ClockState {
        self.state.clocks[GAME_INDEX].1
    }

    /// Snapshot of the built-in `"real"` clock (always `1.0x`, never paused).
    pub fn real(&self) -> ClockState {
        self.state.clocks[REAL_INDEX].1
    }

    /// Scale multiplier of the built-in `"game"` clock.
    pub fn time_scale(&self) -> f32 {
        self.game().scale
    }

    /// Set the scale multiplier of the built-in `"game"` clock.
    pub fn set_scale(&mut self, scale: f32) -> Result<(), ClockError> {
        self.set_clock_scale(ClockId::GAME, scale)
    }

    /// Whether the built-in `"game"` clock is paused.
    pub fn paused(&self) -> bool {
        self.game().paused
    }

    /// Pause or unpause the built-in `"game"` clock.
    pub fn set_paused(&mut self, paused: bool) {
        let _ = self.set_clock_paused(ClockId::GAME, paused);
    }

    /// Add a custom clock initialized to `scale = 1.0`, unpaused, zero elapsed.
    pub fn add_clock(&mut self, id: ClockId) -> Result<(), ClockError> {
        if self.contains_clock(id) {
            return Err(ClockError::AlreadyExists(id));
        }
        self.state.clocks.push((id, ClockState::default()));
        Ok(())
    }

    /// Return the state of `id`, adding it with default settings if absent.
    pub fn ensure_clock(&mut self, id: ClockId) -> ClockState {
        if let Some(state) = self.clock(id) {
            return state;
        }
        let state = ClockState::default();
        self.state.clocks.push((id, state));
        state
    }

    /// Remove a custom clock from the table. Built-in clocks (`"game"`, `"real"`)
    /// cannot be removed.
    pub fn remove_clock(&mut self, id: ClockId) -> Result<ClockState, ClockError> {
        if id.is_game() || id.is_real() {
            return Err(ClockError::CannotRemoveBuiltin(id));
        }
        let pos = self.state.clocks[2..]
            .iter()
            .position(|(existing, _)| *existing == id)
            .ok_or(ClockError::NotFound(id))?;
        Ok(self.state.clocks.remove(pos + 2).1)
    }

    /// Whether `id` exists in the clock table.
    pub fn contains_clock(&self, id: ClockId) -> bool {
        self.clock(id).is_some()
    }

    /// Look up a clock's current state by id.
    pub fn clock(&self, id: ClockId) -> Option<ClockState> {
        if id.is_game() {
            return Some(self.state.clocks[GAME_INDEX].1);
        }
        if id.is_real() {
            return Some(self.state.clocks[REAL_INDEX].1);
        }
        self.state.clocks[2..]
            .iter()
            .find_map(|(existing, state)| (*existing == id).then_some(*state))
    }

    /// Set the scale multiplier of clock `id`. Rejects `"real"` and non-finite or
    /// negative scales.
    pub fn set_clock_scale(&mut self, id: ClockId, scale: f32) -> Result<(), ClockError> {
        if !scale.is_finite() || scale < 0.0 {
            return Err(ClockError::InvalidScale(scale));
        }
        if id.is_real() {
            return Err(ClockError::ImmutableClock(ClockId::REAL));
        }
        let (_, state) = self
            .state
            .clocks
            .iter_mut()
            .find(|(existing, _)| *existing == id)
            .ok_or(ClockError::NotFound(id))?;
        state.scale = scale;
        Ok(())
    }

    /// Pause or unpause clock `id`. Rejects `"real"`.
    pub fn set_clock_paused(&mut self, id: ClockId, paused: bool) -> Result<(), ClockError> {
        if id.is_real() {
            return Err(ClockError::ImmutableClock(ClockId::REAL));
        }
        let (_, state) = self
            .state
            .clocks
            .iter_mut()
            .find(|(existing, _)| *existing == id)
            .ok_or(ClockError::NotFound(id))?;
        state.paused = paused;
        Ok(())
    }

    /// Iterate over every clock id and its current state.
    pub fn clocks(&self) -> impl Iterator<Item = (ClockId, ClockState)> + '_ {
        self.state.clocks.iter().copied()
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
