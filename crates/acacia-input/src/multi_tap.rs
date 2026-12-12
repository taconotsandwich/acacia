//! Pointer click-count and multi-tap streak tracking.
//!
//! Tracks consecutive taps of the same pointer and button within the platform's
//! double-click time and spatial slop so both gameplay actions and routed UI
//! pointer events share one multi-tap count.

use acacia_input_core::window_feed::FeedPointerButton;

use crate::hash::HashMap;

/// Default maximum interval (in seconds) between consecutive clicks/taps in a streak.
pub const DEFAULT_MULTI_TAP_DELAY: f64 = 0.5;
/// Default maximum pointer drift (in logical window pixels) allowed within a streak.
pub const DEFAULT_MULTI_TAP_SLOP: f32 = 5.0;

#[derive(Clone, Copy, Debug, Default)]
struct PointerTapSequence {
    button: Option<FeedPointerButton>,
    count: u32,
    is_pressed: bool,
    chain_valid: bool,
    anchor_pos: [f32; 2],
    pressed_at: f64,
    released_at: Option<f64>,
}

/// Single pointer sample fed into [`PointerMultiTapTracker::advance`].
#[derive(Clone, Copy, Debug)]
pub struct MultiTapSample {
    pub window: u64,
    pub pointer: u64,
    pub time: f64,
    pub position: [f32; 2],
    pub down: Option<FeedPointerButton>,
    pub up: Option<FeedPointerButton>,
    pub any_held: bool,
}

/// Tracks multi-tap click counts per `(window, pointer)` in `acacia-input`.
#[derive(Clone, Debug)]
pub struct PointerMultiTapTracker {
    tap_delay: f64,
    slop: f32,
    pointers: HashMap<(u64, u64), PointerTapSequence>,
}

impl Default for PointerMultiTapTracker {
    fn default() -> Self {
        Self::new(DEFAULT_MULTI_TAP_DELAY, DEFAULT_MULTI_TAP_SLOP)
    }
}

impl PointerMultiTapTracker {
    /// Creates a tracker with explicit delay threshold (seconds) and slop (logical pixels).
    pub fn new(tap_delay: f64, slop: f32) -> Self {
        Self {
            tap_delay: tap_delay.max(0.0),
            slop: slop.max(0.0),
            pointers: HashMap::default(),
        }
    }

    /// Takes the platform's double-click limits, `tap_delay` in seconds and
    /// `slop` in logical pixels, for every streak from here on.
    pub fn set_thresholds(&mut self, tap_delay: f64, slop: f32) {
        self.tap_delay = tap_delay.max(0.0);
        self.slop = slop.max(0.0);
    }

    /// Forgets the streak of `pointer` on `window`: a cancelled press counts
    /// toward no multi-tap, and the next press starts a new streak.
    pub fn cancel_pointer(&mut self, window: u64, pointer: u64) {
        self.pointers.remove(&(window, pointer));
    }

    /// Resets all multi-tap streaks belonging to `window` (for example on focus loss).
    pub fn reset_window(&mut self, window: u64) {
        self.pointers.retain(|&(win, _), _| win != window);
    }

    /// Advances multi-tap state for one pointer sample or edge and returns the active `click_count` (>= 1).
    pub fn advance(&mut self, sample: MultiTapSample) -> u32 {
        let MultiTapSample {
            window,
            pointer,
            time,
            position,
            down,
            up,
            any_held,
        } = sample;
        let state = self.pointers.entry((window, pointer)).or_default();

        if let Some(button) = down.filter(|button| *button != FeedPointerButton::None) {
            let within_gap = state.chain_valid
                && !state.is_pressed
                && state.button == Some(button)
                && state
                    .released_at
                    .is_some_and(|released| (0.0..=self.tap_delay).contains(&(time - released)))
                && distance(position, state.anchor_pos) <= self.slop;
            state.count = if within_gap { state.count.saturating_add(1) } else { 1 };
            state.button = Some(button);
            state.is_pressed = true;
            state.chain_valid = true;
            state.anchor_pos = position;
            state.pressed_at = time;
            state.released_at = None;
        }

        if state.is_pressed {
            let drift = distance(position, state.anchor_pos);
            let held_elapsed = time - state.pressed_at;
            if drift > self.slop || held_elapsed > self.tap_delay || held_elapsed < 0.0 {
                state.chain_valid = false;
            }
        }

        if let Some(button) = up.filter(|button| *button != FeedPointerButton::None) {
            let click_count = if state.is_pressed && state.button == Some(button) && state.chain_valid {
                state.count.max(1)
            } else {
                1
            };
            state.is_pressed = false;
            if state.chain_valid && state.button == Some(button) {
                state.released_at = Some(time);
            } else {
                state.chain_valid = false;
                state.count = 0;
                state.released_at = None;
            }
            return click_count;
        }

        if state.is_pressed && any_held {
            return if state.chain_valid { state.count.max(1) } else { 1 };
        }

        if !state.is_pressed {
            let gap_expired = state
                .released_at
                .is_some_and(|released| time - released > self.tap_delay || time < released);
            if state.chain_valid && (gap_expired || distance(position, state.anchor_pos) > self.slop) {
                state.chain_valid = false;
                state.count = 0;
                state.released_at = None;
            }
        }
        1
    }

    /// Returns the last recorded count for `(window, pointer)` if a streak is currently active.
    pub fn active_count(&self, window: u64, pointer: u64) -> u32 {
        self.pointers
            .get(&(window, pointer))
            .filter(|state| state.chain_valid && state.count > 0)
            .map_or(0, |state| state.count)
    }
}

fn distance(a: [f32; 2], b: [f32; 2]) -> f32 {
    (a[0] - b[0]).hypot(a[1] - b[1])
}

#[cfg(test)]
#[path = "tests/multi_tap/mod.rs"]
mod tests;
