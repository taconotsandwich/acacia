use alloc::vec::Vec;
use core::time::Duration;

use acacia_app::app::App;
use acacia_app::engine::TimeState;
use acacia_app::{MinimalPlugins, Time};
use acacia_ecs::Phase;

use super::{install_script_time, script_time_key};

fn app_with_script_clock() -> App {
    let mut app = App::new();
    app.add_plugins(MinimalPlugins);
    install_script_time(&mut app);
    app
}

#[test]
fn install_provides_the_script_clock() {
    let app = app_with_script_clock();

    assert!(app.world.get_resource::<Time>().is_some());
}

#[test]
fn the_driver_updates_the_single_engine_clock_every_frame() {
    let mut app = app_with_script_clock();

    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(Duration::from_millis(20));
    app.update();

    let time = app.world.resource::<Time>();
    assert_eq!(time.delta_time(), Duration::from_millis(20).as_secs_f32());
    assert_eq!(time.elapsed_time(), Duration::from_millis(20).as_secs_f64());
    assert_eq!(time.frame_count(), 1);
    drop(time);

    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(Duration::from_millis(30));
    app.update();

    let time = app.world.resource::<Time>();
    assert_eq!(time.delta_time(), Duration::from_millis(30).as_secs_f32());
    assert!(time.elapsed_time() > Duration::from_millis(20).as_secs_f64());
    assert_eq!(time.frame_count(), 2);
}

#[test]
fn the_driver_scales_game_delta_and_elapsed_while_real_stays_unscaled() {
    let mut app = app_with_script_clock();
    app.world.resource_mut::<Time>().set_time_scale(0.5).unwrap();

    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(Duration::from_millis(20));
    app.update();

    let time = app.world.resource::<Time>();
    assert_eq!(time.delta_time(), Duration::from_millis(20).as_secs_f32() * 0.5);
    assert_eq!(time.elapsed_time(), Duration::from_millis(20).as_secs_f64() * 0.5);
    assert_eq!(time.unscaled_delta_time(), Duration::from_millis(20).as_secs_f32());
    assert_eq!(time.unscaled_elapsed_time(), Duration::from_millis(20).as_secs_f64());
}

/// Both scripting hosts install the clock. The second install must not add a
/// second driver (a double tick per frame) and must not reset an already-installed
/// clock table.
#[test]
fn a_second_host_install_leaves_one_driver_and_keeps_the_clock() {
    let mut app = app_with_script_clock();
    app.world.resource_mut::<Time>().set_time_scale(0.25).unwrap();

    install_script_time(&mut app);

    assert_eq!(app.world.resource::<Time>().time_scale(), 0.25);
    assert!(
        app.schedule.remove_node(Phase::EarlyUpdate, script_time_key()),
        "the script clock must be installed under its stable node key"
    );
    assert!(
        !app.schedule.remove_node(Phase::EarlyUpdate, script_time_key()),
        "two installs must not leave two script-clock drivers in the schedule"
    );
}

#[test]
fn mixed_script_hosts_observe_one_tick_per_fixed_iteration() {
    use crate::schedule_sets::{NATIVE_SCRIPTS_DECLARED_FIXED_SET, NATIVE_SCRIPTS_FIXED_UPDATE_SET};
    use acacia_ecs::{FixedTimestep, Resource};

    #[derive(Default)]
    struct Observed(Vec<(u8, u64)>);
    impl Resource for Observed {}

    let mut app = app_with_script_clock();
    app.world.insert_resource(FixedTimestep::with_fixed_delta(0.125));
    app.world.resource_mut::<FixedTimestep>().tick_count = 40;
    app.world.insert_resource(Observed::default());
    for (host, set) in [
        (0, NATIVE_SCRIPTS_FIXED_UPDATE_SET),
        (1, NATIVE_SCRIPTS_DECLARED_FIXED_SET),
    ] {
        app.add_exclusive_system_to_set(Phase::FixedUpdate, set, move |world| {
            let tick = world.resource::<Time>().fixed_tick_count();
            world.resource_mut::<Observed>().0.push((host, tick));
        });
    }
    install_script_time(&mut app);
    app.world.resource_mut::<FixedTimestep>().delta_secs = 0.375;
    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(Duration::from_millis(375));
    app.update();
    let time = app.world.resource::<Time>();
    assert_eq!(time.frame_count(), 1);
    assert_eq!(time.fixed_tick_count(), 43);
    assert_eq!(time.fixed_elapsed_time(), 0.375);
    drop(time);
    let mut observed = app.world.resource::<Observed>().0.clone();
    observed.sort_unstable();
    assert_eq!(observed, [(0, 41), (0, 42), (0, 43), (1, 41), (1, 42), (1, 43)]);

    app.world.resource_mut::<FixedTimestep>().delta_secs = 0.03125;
    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_before_schedule(Duration::from_micros(31250));
    app.update();
    assert_eq!(app.world.resource::<Time>().fixed_tick_count(), 43);
    assert_eq!(app.world.resource::<Time>().frame_count(), 2);
}

#[test]
fn fixed_elapsed_tracks_timestep_changes_and_minimal_hosts() {
    let mut app = App::new();
    install_script_time(&mut app);
    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).set_fixed_delta_secs(0.125);
    app.update();
    TimeState::of_mut(&mut app.world.resource_mut::<Time>()).set_fixed_delta_secs(0.25);
    app.update();
    let time = app.world.resource::<Time>();
    assert_eq!(time.fixed_tick_count(), 2);
    assert_eq!(time.fixed_elapsed_time(), 0.375);
}
