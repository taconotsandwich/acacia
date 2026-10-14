//! The script-facing clock and the single host-side driver that fills it.
//!
//! [`TimeResource`] is what every scripting host hands its scripts: the managed
//! C# host reads it through the time FFI, and a native Rust script reads it as
//! `cx.resource::<TimeResource>()` (which is also what backs `cx.delta_time()`).
//! It is a mirror of the engine clock, not a second clock - [`install_script_time`]
//! is the one place that inserts it and the one system that ticks it, so a game
//! gets a live script clock whichever host (or both) is wired.

use acacia_ecs::resource::Resource;

/// Engine time state accessible via FFI.
#[derive(Clone, Copy)]
pub struct TimeResource {
    pub elapsed: f64,
    pub delta_time: f32,
    pub fixed_delta_time: f32,
    pub frame_count: u64,
    pub fixed_tick_count: u64,
    pub fixed_elapsed: f64,
    pub scale: f32,
}

impl Default for TimeResource {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            delta_time: 0.0,
            fixed_delta_time: acacia_ecs::DEFAULT_FIXED_DELTA_SECS,
            frame_count: 0,
            fixed_tick_count: 0,
            fixed_elapsed: 0.0,
            scale: 1.0,
        }
    }
}

impl Resource for TimeResource {}

#[cfg(feature = "managed")]
mod snapshot;
#[cfg(feature = "managed")]
pub(crate) use snapshot::script_time_snapshot;
#[cfg(feature = "managed")]
pub use snapshot::with_script_time_snapshot;

pub const SCRIPT_TIME_SET: &str = "acacia_script_time";

pub const SCRIPT_FIXED_TIME_SET: &str = "acacia_script_fixed_time";

#[cfg(feature = "host-time")]
mod driver {
    use acacia_app::app::App;
    use acacia_ecs::{FixedTimestep, Phase, ScheduleNodeKey, World};

    use super::{TimeResource, SCRIPT_FIXED_TIME_SET, SCRIPT_TIME_SET};
    use crate::schedule_sets::{
        NATIVE_SCRIPTS_DECLARED_FIXED_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET,
    };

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

    /// Install the script clock: the [`TimeResource`] every host hands its
    /// scripts, plus the one `EarlyUpdate` system that mirrors the engine clock
    /// into it.
    ///
    /// Safe to call from every scripting host, in any order and any number of
    /// times: an existing `TimeResource` is left alone (so an authored
    /// `TimeResource.scale` survives re-wiring) and the driver node is upserted
    /// under [`script_time_key`].
    pub fn install_script_time(app: &mut App) {
        if app.world.get_resource::<TimeResource>().is_none() {
            app.add_resource(TimeResource::default());
        }
        app.schedule.upsert_exclusive_system(
            Phase::EarlyUpdate,
            script_time_key(),
            SCRIPT_TIME_SET,
            mirror_engine_time,
        );
        app.schedule.upsert_exclusive_system(
            Phase::FixedUpdate,
            script_fixed_time_key(),
            SCRIPT_FIXED_TIME_SET,
            advance_fixed_time,
        );
        for set in [
            NATIVE_SCRIPTS_FIXED_UPDATE_SET,
            NATIVE_SCRIPTS_DECLARED_FIXED_SET,
        ] {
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
            .unwrap_or_else(|| world.resource::<TimeResource>().fixed_delta_time);
        assert!(
            delta.is_finite() && delta > 0.0,
            "fixed timestep must be finite and positive"
        );
        let time = world.resource_mut::<TimeResource>();
        time.fixed_delta_time = delta;
        time.fixed_tick_count = fixed.map(|(_, tick)| tick).unwrap_or_else(|| {
            time.fixed_tick_count
                .checked_add(1)
                .expect("fixed simulation tick exhausted")
        });
        time.fixed_elapsed += f64::from(delta);
    }

    /// Copy the engine's frame time into the script clock.
    ///
    /// `delta_time` carries the script-owned `TimeResource::scale`; `elapsed` and
    /// `frame_count` are the engine's raw values. `fixed_delta_time` follows the
    /// authoritative [`FixedTimestep`] when the app has one and otherwise keeps
    /// whatever the clock already holds, so a minimal app without a fixed-step
    /// accumulator still reports a sane fixed delta.
    fn mirror_engine_time(world: &mut World) {
        let Some(app_time) = world.get_resource::<acacia_app::Time>() else {
            return;
        };
        let delta_time = app_time.delta_secs();
        let elapsed = app_time.total_secs();
        let frame_count = app_time.frame_count();
        drop(app_time);
        let fixed_delta_time = world
            .get_resource::<FixedTimestep>()
            .map(|fixed| fixed.fixed_delta_secs)
            .unwrap_or_else(|| world.resource::<TimeResource>().fixed_delta_time);
        let scale = world.resource::<TimeResource>().scale;
        let time = world.resource_mut::<TimeResource>();
        time.delta_time = delta_time * scale;
        time.elapsed = elapsed;
        time.frame_count = frame_count;
        time.fixed_delta_time = fixed_delta_time;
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
