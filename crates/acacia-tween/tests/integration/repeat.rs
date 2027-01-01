use super::outcomes::settled;

use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenOutcome, TweenRepeat, TweenSettings, TweenUpdatePhase, runtime,
};

#[test]
fn repeat_units_preserve_complete_round_trips_and_iteration_counts() {
    for (repeat, legs) in [
        (TweenRepeat::ONCE, 1),
        (TweenRepeat::restart(3).unwrap(), 3),
        (TweenRepeat::yoyo(3).unwrap(), 6),
        (TweenRepeat::rewind(3).unwrap(), 6),
        (TweenRepeat::incremental(3).unwrap(), 3),
    ] {
        let mut world = World::new();
        let handle = acacia_tween::engine::clip_play(
            &TweenClip::delay(0.25)
                .unwrap()
                .with(TweenSettings {
                    repeat,
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        assert_eq!(
            acacia_tween::engine::handle_get_snapshot(&handle, &world)
                .unwrap()
                .duration,
            0.25 * legs as f64
        );
        runtime::advance(
            &mut world,
            0.25 * legs as f64 - 0.125,
            TweenClock::GAME,
            TweenUpdatePhase::Update,
        )
        .unwrap();
        assert!(acacia_tween::engine::handle_is_active(&handle, &world));
        let mut wait = acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap();
        runtime::advance(&mut world, 0.125, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        let result = settled(&mut wait);
        assert_eq!(result.completed_cycles, legs);
        assert_eq!(result.outcome, TweenOutcome::Completed);
    }
}

#[test]
fn finite_repeat_counts_reject_zero_and_round_trip_conversion_does_not_overflow() {
    for repeat in [
        TweenRepeat::restart(0),
        TweenRepeat::yoyo(0),
        TweenRepeat::rewind(0),
        TweenRepeat::incremental(0),
    ] {
        assert!(repeat.is_err());
    }
    let clip = TweenClip::delay(1.)
        .unwrap()
        .with(TweenSettings {
            repeat: TweenRepeat::yoyo(u32::MAX).unwrap(),
            ..Default::default()
        })
        .unwrap();
    assert_eq!(clip.duration(), u32::MAX as f64 * 2.);
    for mode in [
        TweenCycleMode::Restart,
        TweenCycleMode::Yoyo,
        TweenCycleMode::Rewind,
        TweenCycleMode::Incremental,
    ] {
        let settings = TweenSettings {
            repeat: TweenRepeat::forever(mode),
            ..Default::default()
        };
        assert!(TweenClip::delay(0.).unwrap().with(settings.clone()).is_err());
        assert_eq!(
            TweenClip::delay(1.).unwrap().with(settings).unwrap().duration(),
            f64::INFINITY
        );
    }
}

#[test]
fn incremental_vec4_output_accumulates_cycle_displacement() {
    use acacia_tween::TweenPlugin;
    use std::sync::{Arc, Mutex};
    let mut world = World::new();
    let value = Arc::new(Mutex::new(acacia_core::Vector4::ZERO));
    let capture = value.clone();
    let target =
        acacia_tween::engine::target_output(acacia_core::Vector4::ZERO, move |_, v| *capture.lock().unwrap() = v)
            .unwrap();
    acacia_tween::engine::clip_play(
        &TweenClip::sequence()
            .append(
                TweenClip::to(
                    target,
                    acacia_core::Vector4::new(2., 4., 6., 8.),
                    1.,
                    Default::default(),
                )
                .unwrap(),
            )
            .unwrap()
            .with(TweenSettings {
                repeat: TweenRepeat::incremental(3).unwrap(),
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(&mut world, 2.5, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(*value.lock().unwrap(), acacia_core::Vector4::new(5., 10., 15., 20.));
}

#[test]
fn incremental_vec4_output_subtracts_nonzero_origin_from_cycle_displacement() {
    use acacia_tween::TweenPlugin;
    use std::sync::{Arc, Mutex};
    let mut world = World::new();
    let value = Arc::new(Mutex::new(acacia_core::Vector4::ZERO));
    let capture = value.clone();
    let target =
        acacia_tween::engine::target_output(acacia_core::Vector4::ZERO, move |_, v| *capture.lock().unwrap() = v)
            .unwrap();
    acacia_tween::engine::clip_play(
        &TweenClip::sequence()
            .append(
                TweenClip::from_to(
                    target,
                    acacia_core::Vector4::new(1., 2., 3., 4.),
                    acacia_core::Vector4::new(3., 6., 9., 12.),
                    1.,
                    Default::default(),
                )
                .unwrap(),
            )
            .unwrap()
            .with(TweenSettings {
                repeat: TweenRepeat::incremental(3).unwrap(),
                clock: TweenClock::Manual,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    runtime::advance(&mut world, 1.5, TweenClock::Manual, TweenUpdatePhase::Update).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).invoked, 1);
    assert_eq!(*value.lock().unwrap(), acacia_core::Vector4::new(4., 8., 12., 16.));
}
