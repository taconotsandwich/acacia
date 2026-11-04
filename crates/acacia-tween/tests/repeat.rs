#[path = "support/outcomes.rs"]
mod outcomes;
use outcomes::settled;

use acacia_ecs::World;
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenOutcome, TweenRepeat, TweenSettings,
    TweenUpdatePhase, runtime,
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
        let handle = TweenClip::delay(0.25)
            .unwrap()
            .with(TweenSettings {
                repeat,
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
        assert_eq!(
            handle.get_snapshot(&world).unwrap().duration,
            0.25 * legs as f64
        );
        runtime::advance(
            &mut world,
            0.25 * legs as f64 - 0.125,
            TweenClock::Scaled,
            TweenUpdatePhase::Update,
        )
        .unwrap();
        assert!(handle.is_active(&world));
        let mut wait = handle.wait_async(&mut world, None).unwrap();
        runtime::advance(
            &mut world,
            0.125,
            TweenClock::Scaled,
            TweenUpdatePhase::Update,
        )
        .unwrap();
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
        assert!(
            TweenClip::delay(0.)
                .unwrap()
                .with(settings.clone())
                .is_err()
        );
        assert_eq!(
            TweenClip::delay(1.)
                .unwrap()
                .with(settings)
                .unwrap()
                .duration(),
            f64::INFINITY
        );
    }
}
