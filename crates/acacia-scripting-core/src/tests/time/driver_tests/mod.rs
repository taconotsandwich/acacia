use core::time::Duration;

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
