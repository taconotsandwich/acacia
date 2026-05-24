//! Per-app configuration for snapshot interpolation.
//!
//! Two concerns live here:
//!
//! - [`InterpolationConfig`]: the static tunables (render delay,
//!   extrapolation cap). One per `App`; gameplay code may mutate it
//!   at runtime via `ResMut<InterpolationConfig>`.
//! - [`RenderClock`]: the client-side estimate of the *current server
//!   tick* the renderer should target. The ingest system updates this
//!   whenever a new `ReplicationMessage` arrives (`max(latest_seen,
//!   incoming.tick)`); the apply system reads it.
//!
//! The render clock is decoupled from the replication clock so that
//! the server's authoritative tick counter is not assumed to live on
//! the client.

use acacia_core::Resource;

/// Render-delay + extrapolation cap.
///
/// Defaults follow the spec:
/// - `interpolation_delay = 1` tick at the configured server rate
///   (~33ms at 30Hz, ~16ms at 60Hz).
/// - `extrapolation_cap = 6` ticks at 30Hz, which is ~200ms.
///
/// Both are in *server ticks* so that the math composes with
/// `ReplicationMessage::tick` without conversion.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct InterpolationConfig {
    /// Number of ticks behind the latest received server tick at which
    /// the renderer should sample. Render tick =
    /// `latest_server_tick - interpolation_delay`.
    pub interpolation_delay: u32,
    /// Maximum number of ticks past the newest buffered snapshot we
    /// will extrapolate before freezing. ~6 ticks at 30Hz ≈ 200ms.
    pub extrapolation_cap: u32,
}

impl InterpolationConfig {
    /// Spec-aligned defaults: delay=1, cap=6.
    pub const fn default_const() -> Self {
        Self {
            interpolation_delay: 1,
            extrapolation_cap: 6,
        }
    }

    /// New config with explicit values.
    pub const fn new(interpolation_delay: u32, extrapolation_cap: u32) -> Self {
        Self {
            interpolation_delay,
            extrapolation_cap,
        }
    }

    /// Builder-style: override the delay.
    pub const fn with_delay(mut self, ticks: u32) -> Self {
        self.interpolation_delay = ticks;
        self
    }

    /// Builder-style: override the cap.
    pub const fn with_cap(mut self, ticks: u32) -> Self {
        self.extrapolation_cap = ticks;
        self
    }
}

impl Default for InterpolationConfig {
    fn default() -> Self {
        Self::default_const()
    }
}

impl Resource for InterpolationConfig {}

/// Client-side estimate of the current server tick.
///
/// Updated by [`net_interp_ingest`](crate::interpolation::net_interp_ingest)
/// whenever a `ReplicationMessage` arrives. Read by
/// [`net_interp_apply`](crate::interpolation::net_interp_apply) to compute
/// the render tick.
///
/// Starts at `0`; the first message bumps it to that message's tick.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct RenderClock {
    /// The highest server tick we have observed in an inbound
    /// `ReplicationMessage`.
    pub latest_server_tick: u32,
}

impl RenderClock {
    pub const fn new() -> Self {
        Self {
            latest_server_tick: 0,
        }
    }

    /// Advance the clock to `tick` if it is newer.
    pub fn observe(&mut self, tick: u32) {
        if tick > self.latest_server_tick {
            self.latest_server_tick = tick;
        }
    }

    /// Render tick = `latest_server_tick - delay`, saturating at 0.
    pub fn render_tick(&self, delay: u32) -> u32 {
        self.latest_server_tick.saturating_sub(delay)
    }
}

impl Resource for RenderClock {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_match_spec() {
        let c = InterpolationConfig::default();
        assert_eq!(c.interpolation_delay, 1);
        assert_eq!(c.extrapolation_cap, 6);
    }

    #[test]
    fn render_clock_only_advances_forward() {
        let mut rc = RenderClock::new();
        rc.observe(5);
        assert_eq!(rc.latest_server_tick, 5);
        rc.observe(3);
        assert_eq!(rc.latest_server_tick, 5);
        rc.observe(7);
        assert_eq!(rc.latest_server_tick, 7);
    }

    #[test]
    fn render_tick_saturates_at_zero() {
        let mut rc = RenderClock::new();
        rc.observe(2);
        assert_eq!(rc.render_tick(1), 1);
        assert_eq!(rc.render_tick(5), 0); // saturating
    }
}
