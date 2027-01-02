//! The unified script clock driver and managed-callback timing snapshots.
//!
//! Both managed C# scripts and native Rust scripts read the single authoritative
//! [`acacia_app::Time`] resource. [`install_script_time`] is the one place that
//! ensures `Time` exists and drives its fixed-step counters from
//! `FixedTimestep`, so a game gets a live clock whichever host (or both) is
//! wired.

use acacia_app::Time;

/// Per-dispatch timing snapshot passed across managed script callbacks.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TimeSnapshot {
    pub elapsed: f64,
    pub delta_time: f32,
    pub unscaled_elapsed: f64,
    pub unscaled_delta_time: f32,
    pub fixed_delta_time: f32,
    pub frame_count: u64,
    pub fixed_tick_count: u64,
    pub fixed_elapsed: f64,
    /// The `"game"` clock's scale.
    pub scale: f32,
    /// Whether the `"game"` clock is paused.
    pub paused: bool,
}

impl Default for TimeSnapshot {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            delta_time: 0.0,
            unscaled_elapsed: 0.0,
            unscaled_delta_time: 0.0,
            fixed_delta_time: acacia_ecs::DEFAULT_FIXED_DELTA_SECS,
            frame_count: 0,
            fixed_tick_count: 0,
            fixed_elapsed: 0.0,
            scale: 1.0,
            paused: false,
        }
    }
}

impl TimeSnapshot {
    pub fn from_time(time: &Time) -> Self {
        Self {
            elapsed: time.elapsed_time(),
            delta_time: time.delta_time(),
            unscaled_elapsed: time.unscaled_elapsed_time(),
            unscaled_delta_time: time.unscaled_delta_time(),
            fixed_delta_time: time.fixed_delta_time(),
            frame_count: time.frame_count(),
            fixed_tick_count: time.fixed_tick_count(),
            fixed_elapsed: time.fixed_elapsed_time(),
            scale: time.time_scale(),
            paused: time.paused(),
        }
    }

    /// A `Time` at this snapshot. A scale `Time` refuses (not finite, or
    /// negative) leaves the `"game"` clock at normal speed.
    pub fn to_time(self) -> Time {
        let mut state = acacia_app::engine::TimeState::new();
        state.set_total_secs(self.elapsed);
        state.set_delta_secs(self.delta_time);
        state.set_unscaled_total_secs(self.unscaled_elapsed);
        state.set_unscaled_delta_secs(self.unscaled_delta_time);
        state.set_fixed_delta_secs(self.fixed_delta_time);
        state.set_frame_count(self.frame_count);
        state.set_fixed_tick_count(self.fixed_tick_count);
        state.set_fixed_elapsed_secs(self.fixed_elapsed);
        let mut time = state.into_time();
        time.set_paused(self.paused);
        // A refused scale changes nothing, so the new clock keeps normal speed.
        let _ = time.set_time_scale(self.scale);
        time
    }
}

#[cfg(feature = "managed")]
mod snapshot;
#[cfg(feature = "managed")]
pub use snapshot::{script_time_snapshot, set_script_time_snapshot, with_script_time_snapshot};

pub const SCRIPT_TIME_SET: &str = "acacia_script_time";

pub const SCRIPT_FIXED_TIME_SET: &str = "acacia_script_fixed_time";

#[cfg(feature = "host-time")]
mod driver {
    use acacia_app::Time;
    use acacia_app::app::App;
    use acacia_app::engine::TimeState;
    use acacia_ecs::{FixedTimestep, Phase, ScheduleNodeKey, World};

    use super::{SCRIPT_FIXED_TIME_SET, SCRIPT_TIME_SET};
    use crate::schedule_sets::{NATIVE_SCRIPTS_DECLARED_FIXED_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET};

    /// The [`ScheduleNodeKey`] namespace for the script clock. Disjoint from the
    /// managed lifecycle namespaces and the native Rust-script ones.
    const SCRIPT_TIME_NAMESPACE: u64 = u64::from_be_bytes(*b"ACSCTIME");

    /// The schedule node key of the script-clock driver.
    ///
    /// The key is what makes [`install_script_time`] idempotent: both scripting
    /// hosts call it, and the keyed upsert replaces the node instead of adding a
    /// second one, so a build running C# and Rust scripts together still ticks
    /// the clock exactly once per frame.
    pub const fn script_time_key() -> ScheduleNodeKey {
        ScheduleNodeKey::new(SCRIPT_TIME_NAMESPACE, 0)
    }

    pub const fn script_fixed_time_key() -> ScheduleNodeKey {
        ScheduleNodeKey::new(SCRIPT_TIME_NAMESPACE, 1)
    }

    /// Install the script clock systems over the single [`Time`] resource.
    ///
    /// Safe to call from every scripting host, in any order and any number of
    /// times: an existing `Time` resource is left alone (so clock scales survive
    /// re-wiring) and the driver nodes are upserted under [`script_time_key`]
    /// and [`script_fixed_time_key`].
    pub fn install_script_time(app: &mut App) {
        if app.world.get_resource::<Time>().is_none() {
            app.add_resource(acacia_app::engine::TimeState::new().into_time());
        }
        app.schedule.upsert_exclusive_system(
            Phase::EarlyUpdate,
            script_time_key(),
            SCRIPT_TIME_SET,
            sync_fixed_delta_time,
        );
        app.schedule.upsert_exclusive_system(
            Phase::FixedUpdate,
            script_fixed_time_key(),
            SCRIPT_FIXED_TIME_SET,
            advance_fixed_time,
        );
        for set in [NATIVE_SCRIPTS_FIXED_UPDATE_SET, NATIVE_SCRIPTS_DECLARED_FIXED_SET] {
            app.schedule
                .configure_set_order(Phase::FixedUpdate, SCRIPT_FIXED_TIME_SET, set);
        }
    }

    fn advance_fixed_time(world: &mut World) {
        let fixed = world
            .get_resource::<FixedTimestep>()
            .map(|fixed| (fixed.fixed_delta_secs, fixed.tick_count));
        let delta = fixed
            .map(|(delta, _)| delta)
            .unwrap_or_else(|| world.resource::<Time>().fixed_delta_time());
        let mut time = world.resource_mut::<Time>();
        TimeState::of_mut(&mut time).advance_fixed_tick(delta, fixed.map(|(_, tick)| tick));
    }

    /// Sync `FixedTimestep`'s fixed interval into [`Time`] every frame.
    fn sync_fixed_delta_time(world: &mut World) {
        let Some(fixed_delta_time) = world
            .get_resource::<FixedTimestep>()
            .map(|fixed| fixed.fixed_delta_secs)
        else {
            return;
        };
        if let Some(mut time) = world.get_resource_mut::<Time>() {
            TimeState::of_mut(&mut time).set_fixed_delta_secs(fixed_delta_time);
        }
    }
}

#[cfg(feature = "host-time")]
pub use driver::{install_script_time, script_fixed_time_key, script_time_key};

#[cfg(test)]
#[path = "tests/time/mod.rs"]
mod tests;

#[cfg(all(test, feature = "host-time"))]
#[path = "tests/time/driver_tests/mod.rs"]
mod driver_tests;

#[cfg(all(test, feature = "managed"))]
#[path = "tests/time/snapshot_tests/mod.rs"]
mod snapshot_tests;
