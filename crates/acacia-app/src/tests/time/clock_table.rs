use super::*;
use crate::controlled_clock::ControlledClock;
use crate::{App, DefaultPlugins};
use acacia_ecs::Phase;

#[test]
fn clock_table_initializes_game_and_real_clocks() {
    let time = Time::new();
    let game = time.clock(ClockId::GAME).expect("game clock must exist");
    let real = time.clock(ClockId::REAL).expect("real clock must exist");
    assert_eq!(game, ClockState::default());
    assert_eq!(real, ClockState::default());
    assert_eq!(time.time_scale(), 1.0);
    assert!(!time.paused());
}

#[test]
fn real_clock_ignores_and_rejects_scale_pause_and_removal() {
    let mut time = Time::new();
    assert_eq!(
        time.set_clock_scale(ClockId::REAL, 0.5),
        Err(ClockError::ImmutableClock(ClockId::REAL))
    );
    assert_eq!(
        time.set_clock_paused(ClockId::REAL, true),
        Err(ClockError::ImmutableClock(ClockId::REAL))
    );
    assert_eq!(
        time.remove_clock(ClockId::REAL),
        Err(ClockError::CannotRemoveBuiltin(ClockId::REAL))
    );
    assert_eq!(
        time.remove_clock(ClockId::GAME),
        Err(ClockError::CannotRemoveBuiltin(ClockId::GAME))
    );

    time.set_scale(0.0).unwrap();
    time.state.advance_seconds_before_schedule(0.25);

    assert_eq!(time.delta_secs(), 0.0);
    assert_eq!(time.total_secs(), 0.0);
    assert_eq!(time.unscaled_delta_secs(), 0.25);
    assert_eq!(time.unscaled_total_secs(), 0.25);
    assert_eq!(time.real().scale, 1.0);
    assert!(!time.real().paused);
}

#[test]
fn custom_clocks_scale_pause_and_reject_invalid_inputs() {
    let mut time = Time::new();
    let ui = ClockId::from_static("ui");
    let cutscene = ClockId::from_static("cutscene");

    time.add_clock(ui).unwrap();
    time.add_clock(cutscene).unwrap();
    assert_eq!(time.add_clock(ui), Err(ClockError::AlreadyExists(ui)));
    assert_eq!(time.set_clock_scale(ui, -0.5), Err(ClockError::InvalidScale(-0.5)));
    assert!(matches!(
        time.set_clock_scale(ui, f32::NAN),
        Err(ClockError::InvalidScale(scale)) if scale.is_nan()
    ));

    time.set_scale(0.0).unwrap();
    time.set_clock_scale(ui, 2.0).unwrap();
    time.set_clock_paused(cutscene, true).unwrap();

    time.state.advance_seconds_before_schedule(0.125);
    assert_eq!(time.delta_secs(), 0.0);
    assert_eq!(time.unscaled_delta_secs(), 0.125);
    assert_eq!(time.clock(ui).unwrap().delta_secs, 0.25);
    assert_eq!(time.clock(ui).unwrap().elapsed_secs, 0.25);
    assert_eq!(time.clock(cutscene).unwrap().delta_secs, 0.0);
    assert_eq!(time.clock(cutscene).unwrap().elapsed_secs, 0.0);

    time.set_clock_paused(cutscene, false).unwrap();
    time.set_clock_scale(cutscene, 0.5).unwrap();
    time.state.advance_seconds_before_schedule(0.25);
    assert_eq!(time.clock(cutscene).unwrap().delta_secs, 0.125);
    assert_eq!(time.clock(cutscene).unwrap().elapsed_secs, 0.125);

    let removed = time.remove_clock(ui).unwrap();
    assert_eq!(removed.elapsed_secs, 0.75);
    assert!(!time.contains_clock(ui));
}

#[derive(Default)]
struct FixedTicks(u32);
impl Resource for FixedTicks {}

fn count_fixed_ticks(mut count: acacia_ecs::ResMut<FixedTicks>) {
    count.0 += 1;
}

#[test]
fn fixed_timestep_and_controlled_clock_obey_game_clock() {
    let mut app = App::new();
    app.add_plugins(DefaultPlugins);
    app.add_resource(FixedTicks::default());
    app.schedule.add_system(Phase::FixedUpdate, count_fixed_ticks);

    app.world.resource_mut::<Time>().set_scale(0.0).unwrap();
    crate::engine::TimeState::of_mut(&mut app.world.resource_mut::<Time>()).advance_seconds_before_schedule(0.125);
    app.update();
    assert_eq!(app.world.resource::<FixedTicks>().0, 0);
    assert_eq!(app.world.resource::<Time>().unscaled_total_secs(), 0.125);

    app.world.resource_mut::<Time>().set_scale(1.0).unwrap();
    let clock = ControlledClock {
        frame_delta: 0.05,
        fixed_delta: None,
    };
    clock.advance(&mut app);
    app.update();
    let ticks_before_pause = app.world.resource::<FixedTicks>().0;
    assert!(ticks_before_pause > 0);

    app.world.resource_mut::<Time>().set_paused(true);
    clock.advance(&mut app);
    app.update();
    assert_eq!(app.world.resource::<FixedTicks>().0, ticks_before_pause);
}

/// A time whose game clock runs at `game_scale` and that holds the custom
/// clock `"cutscene"` at twice real time.
fn time_with_cutscene_clock(game_scale: f32) -> (Time, ClockId) {
    let cutscene = ClockId::new("cutscene").unwrap();
    let mut time = Time::new();
    time.set_scale(game_scale).unwrap();
    time.add_clock(cutscene).unwrap();
    time.set_clock_scale(cutscene, 2.0).unwrap();
    (time, cutscene)
}

#[test]
fn a_fixed_step_is_game_time_and_other_clocks_take_it_over_the_game_scale() {
    let (time, cutscene) = time_with_cutscene_clock(0.5);
    let state = TimeState::of(&time);

    assert_eq!(state.fixed_step_secs(ClockId::GAME, 0.25), Some(0.25));
    assert_eq!(state.fixed_step_secs(ClockId::REAL, 0.25), Some(0.5));
    assert_eq!(state.fixed_step_secs(cutscene, 0.25), Some(1.0));
    assert_eq!(state.fixed_step_secs(ClockId::new("absent").unwrap(), 0.25), None);
}

#[test]
fn a_fixed_step_does_not_advance_a_paused_clock_or_one_at_scale_zero() {
    let (mut time, cutscene) = time_with_cutscene_clock(0.5);

    time.set_clock_paused(cutscene, true).unwrap();
    assert_eq!(TimeState::of(&time).fixed_step_secs(cutscene, 0.25), Some(0.0));
    assert_eq!(TimeState::of(&time).fixed_step_secs(ClockId::REAL, 0.25), Some(0.5));

    time.set_clock_paused(cutscene, false).unwrap();
    time.set_clock_scale(cutscene, 0.0).unwrap();
    assert_eq!(TimeState::of(&time).fixed_step_secs(cutscene, 0.25), Some(0.0));
}

#[test]
fn a_fixed_step_stepped_by_hand_while_the_game_clock_stands_is_real_time() {
    let (mut time, cutscene) = time_with_cutscene_clock(0.0);
    let stopped = TimeState::of(&time);
    assert_eq!(stopped.fixed_step_secs(ClockId::GAME, 0.25), Some(0.0));
    assert_eq!(stopped.fixed_step_secs(ClockId::REAL, 0.25), Some(0.25));
    assert_eq!(stopped.fixed_step_secs(cutscene, 0.25), Some(0.5));

    time.set_scale(4.0).unwrap();
    time.set_paused(true);
    let paused = TimeState::of(&time);
    assert_eq!(paused.fixed_step_secs(ClockId::GAME, 0.25), Some(0.0));
    assert_eq!(paused.fixed_step_secs(ClockId::REAL, 0.25), Some(0.25));
    assert_eq!(paused.fixed_step_secs(cutscene, 0.25), Some(0.5));
}

#[test]
fn clocks_lists_the_built_in_clocks_then_custom_clocks_in_order() {
    let mut time = Time::new();
    let ui = ClockId::from_static("ui");
    let cutscene = ClockId::from_static("cutscene");
    time.add_clock(ui).unwrap();
    time.add_clock(cutscene).unwrap();
    time.set_clock_scale(ui, 2.0).unwrap();
    time.set_clock_paused(cutscene, true).unwrap();

    let clocks = time.clocks().collect::<Vec<_>>();
    assert_eq!(
        clocks,
        [
            (ClockId::GAME, ClockState::default()),
            (ClockId::REAL, ClockState::default()),
            (
                ui,
                ClockState {
                    scale: 2.0,
                    ..ClockState::default()
                }
            ),
            (
                cutscene,
                ClockState {
                    paused: true,
                    ..ClockState::default()
                }
            ),
        ]
    );
}
