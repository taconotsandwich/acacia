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
pub struct TimeResource {
    pub elapsed: f64,
    pub delta_time: f32,
    pub fixed_delta_time: f32,
    pub frame_count: u64,
    pub scale: f32,
}

impl Default for TimeResource {
    fn default() -> Self {
        Self {
            elapsed: 0.0,
            delta_time: 0.0,
            fixed_delta_time: acacia_ecs::DEFAULT_FIXED_DELTA_SECS,
            frame_count: 0,
            scale: 1.0,
        }
    }
}

impl Resource for TimeResource {}

#[cfg(feature = "host-time")]
mod driver {
    use acacia_app::app::App;
    use acacia_ecs::{FixedTimestep, Phase, ScheduleNodeKey, World};

    use super::TimeResource;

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
            "",
            mirror_engine_time,
        );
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
pub use driver::{install_script_time, script_time_key};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_values() {
        let t = TimeResource::default();
        assert_eq!(t.elapsed, 0.0);
        assert_eq!(t.delta_time, 0.0);
        assert_eq!(t.fixed_delta_time, acacia_ecs::DEFAULT_FIXED_DELTA_SECS);
        assert_eq!(t.frame_count, 0);
        assert_eq!(t.scale, 1.0);
    }
}

#[cfg(all(test, feature = "host-time"))]
mod driver_tests {
    use std::time::Duration;

    use acacia_app::app::App;
    use acacia_app::{MinimalPlugins, Time};
    use acacia_ecs::Phase;

    use super::{install_script_time, script_time_key, TimeResource};

    fn app_with_script_clock() -> App {
        let mut app = App::new();
        app.add_plugins(MinimalPlugins);
        install_script_time(&mut app);
        app
    }

    #[test]
    fn install_provides_the_script_clock() {
        let app = app_with_script_clock();

        assert!(app.world.get_resource::<TimeResource>().is_some());
    }

    #[test]
    fn the_driver_mirrors_the_engine_clock_every_frame() {
        let mut app = app_with_script_clock();

        app.world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_millis(20));
        app.update();

        let time = app.world.resource::<TimeResource>();
        assert_eq!(time.delta_time, Duration::from_millis(20).as_secs_f32());
        assert_eq!(time.elapsed, Duration::from_millis(20).as_secs_f64());
        assert_eq!(time.frame_count, 1);
        drop(time);

        app.world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_millis(30));
        app.update();

        let time = app.world.resource::<TimeResource>();
        assert_eq!(time.delta_time, Duration::from_millis(30).as_secs_f32());
        assert!(time.elapsed > Duration::from_millis(20).as_secs_f64());
        assert_eq!(time.frame_count, 2);
    }

    #[test]
    fn the_driver_scales_delta_without_scaling_elapsed() {
        let mut app = app_with_script_clock();
        app.world.resource_mut::<TimeResource>().scale = 0.5;

        app.world
            .resource_mut::<Time>()
            .advance_before_schedule(Duration::from_millis(20));
        app.update();

        let time = app.world.resource::<TimeResource>();
        assert_eq!(
            time.delta_time,
            Duration::from_millis(20).as_secs_f32() * 0.5
        );
        assert_eq!(time.elapsed, Duration::from_millis(20).as_secs_f64());
    }

    /// Both scripting hosts install the clock. The second install must not add a
    /// second driver (a double tick per frame) and must not reset the script-owned
    /// `scale` of an already-installed clock.
    #[test]
    fn a_second_host_install_leaves_one_driver_and_keeps_the_clock() {
        let mut app = app_with_script_clock();
        app.world.resource_mut::<TimeResource>().scale = 0.25;

        install_script_time(&mut app);

        assert_eq!(app.world.resource::<TimeResource>().scale, 0.25);
        assert!(
            app.schedule
                .remove_node(Phase::EarlyUpdate, script_time_key()),
            "the script clock must be installed under its stable node key"
        );
        assert!(
            !app.schedule
                .remove_node(Phase::EarlyUpdate, script_time_key()),
            "two installs must not leave two script-clock drivers in the schedule"
        );
    }
}
