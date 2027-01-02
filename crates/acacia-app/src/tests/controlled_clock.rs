use super::*;

#[test]
fn install_refuses_an_invalid_clock_before_touching_the_app() {
    let mut app = App::new();
    let too_long = ControlledClock {
        frame_delta: 0.5,
        fixed_delta: None,
    };

    let error = too_long.install(&mut app).unwrap_err();
    assert_eq!(error, ControlledClockError::InvalidFrameDelta { value: 0.5 });
    assert_eq!(
        error.to_string(),
        "controlled runtime frame delta must be finite and between 0.00001 and 0.1 seconds, found 0.5"
    );
    assert!(app.world.get_resource::<Time>().is_none());
    assert!(app.world.get_resource::<FixedTimestep>().is_none());
}

#[test]
fn install_adds_the_clocks_and_restarts_the_fixed_step() {
    let mut app = App::new();
    let clock = ControlledClock {
        frame_delta: 0.05,
        fixed_delta: Some(0.02),
    };
    clock.install(&mut app).unwrap();
    assert_eq!(app.world.resource::<Time>().frame_count(), 0);
    assert_eq!(app.world.resource::<FixedTimestep>().fixed_delta_secs, 0.02);

    {
        let mut fixed = app.world.resource_mut::<FixedTimestep>();
        fixed.delta_secs = 0.1;
        fixed.accumulator = 0.5;
    }
    let keep_rate = ControlledClock {
        fixed_delta: None,
        ..clock
    };
    keep_rate.install(&mut app).unwrap();
    let fixed = app.world.resource::<FixedTimestep>();
    assert_eq!(fixed.fixed_delta_secs, 0.02);
    assert_eq!(fixed.delta_secs, 0.0);
    assert_eq!(fixed.accumulator, 0.0);
}

fn run_frames(clock: ControlledClock, app: &mut App, frames: usize) {
    for _ in 0..frames {
        clock.advance(app);
        app.update();
    }
}

#[test]
fn a_delayed_destroy_counts_game_time() {
    let mut app = App::new();
    let clock = ControlledClock {
        frame_delta: 0.0625,
        fixed_delta: None,
    };
    clock.install(&mut app).unwrap();
    let entity = app.world.spawn();
    app.world.push_delayed_destroy(entity, 0.125);

    app.world.resource_mut::<Time>().set_paused(true);
    run_frames(clock, &mut app, 8);
    assert!(
        app.world.is_alive(entity),
        "half a second of frames with the game paused counted toward the delay"
    );

    app.world.resource_mut::<Time>().set_paused(false);
    app.world.resource_mut::<Time>().set_time_scale(2.0).unwrap();
    run_frames(clock, &mut app, 1);
    assert!(
        !app.world.is_alive(entity),
        "one frame at double speed is the whole delay of game time"
    );
}
