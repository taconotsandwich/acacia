#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use outcomes::settled;

use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenOutcome, TweenSettings, TweenTarget,
    TweenUpdatePhase, runtime,
};
use glam::Vec3;
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn world() -> (World, acacia_core::Entity) {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    (world, entity)
}

#[test]
fn infinite_completion_finishes_the_current_directional_leg() {
    for (cycle_mode, expected) in [
        (TweenCycleMode::Restart, 10.0),
        (TweenCycleMode::Yoyo, 0.0),
        (TweenCycleMode::Rewind, 0.0),
        (TweenCycleMode::Incremental, 20.0),
    ] {
        let (mut world, entity) = world();
        let handle = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            Vec3::X * 10.0,
            1.0,
            TweenSettings {
                repeat: acacia_tween::TweenRepeat::forever(cycle_mode),
                ..Default::default()
            },
        )
        .unwrap()
        .play(&mut world)
        .unwrap();
        runtime::advance(
            &mut world,
            1.25,
            TweenClock::Scaled,
            TweenUpdatePhase::Update,
        )
        .unwrap();
        handle.pause(&mut world).unwrap();
        let mut wait = handle.wait_async(&mut world, None).unwrap();
        handle.complete(&mut world).unwrap();
        let result = settled(&mut wait);
        assert_eq!(result.outcome, TweenOutcome::Completed);
        assert_eq!(result.completed_cycles, 2);
        assert_eq!(result.elapsed, 2.0);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position
                .x,
            expected
        );
    }
}

#[test]
fn forced_completion_activates_frozen_children_and_delivers_crossed_markers_once() {
    let (mut world, entity) = world();
    let target = TweenTarget::local_position_3d(entity).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let observed = calls.clone();
    let clip = TweenClip::to(target.clone(), Vec3::X * 10.0, 1.0, Default::default())
        .unwrap()
        .append(
            TweenClip::to(
                target,
                Vec3::X * 20.0,
                1.0,
                TweenSettings {
                    time_scale: 0.0,
                    ..Default::default()
                },
            )
            .unwrap(),
        )
        .unwrap()
        .insert(
            0.5,
            TweenClip::callback(move |_| {
                observed.fetch_add(1, Ordering::Relaxed);
            }),
        )
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    handle.complete(&mut world).unwrap();
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        20.0
    );
    assert_eq!(calls.load(Ordering::Relaxed), 0);
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    handle.complete(&mut world).unwrap();
    assert!(runtime::dispatch(&mut world).is_empty());
    assert_eq!(calls.load(Ordering::Relaxed), 1);
}

#[test]
fn finite_duration_overflow_is_rejected_in_settings_and_composition() {
    assert!(
        TweenClip::delay(f64::MAX)
            .unwrap()
            .with(TweenSettings {
                repeat: acacia_tween::TweenRepeat::restart(2).unwrap(),
                ..Default::default()
            })
            .is_err()
    );
    assert!(
        TweenClip::delay(f64::MAX)
            .unwrap()
            .with(TweenSettings {
                time_scale: 0.5,
                ..Default::default()
            })
            .is_err()
    );
    assert!(
        TweenClip::delay(f64::MAX)
            .unwrap()
            .append(TweenClip::delay(f64::MAX).unwrap())
            .is_err()
    );
}

#[test]
fn turning_around_does_not_deliver_an_endpoint_marker_twice() {
    use std::sync::Mutex;
    for mode in [
        TweenCycleMode::Yoyo,
        TweenCycleMode::Rewind,
        TweenCycleMode::Restart,
    ] {
        for steps in [vec![2.0], vec![0.25; 8]] {
            let (mut world, _) = world();
            let calls = Arc::new(Mutex::new(Vec::new()));
            let first = calls.clone();
            let last = calls.clone();
            TweenClip::callback(move |_| first.lock().unwrap().push(0))
                .append(TweenClip::delay(1.0).unwrap())
                .unwrap()
                .append(TweenClip::callback(move |_| last.lock().unwrap().push(1)))
                .unwrap()
                .with(TweenSettings {
                    repeat: match mode {
                        TweenCycleMode::Yoyo => acacia_tween::TweenRepeat::yoyo(1).unwrap(),
                        TweenCycleMode::Rewind => acacia_tween::TweenRepeat::rewind(1).unwrap(),
                        _ => acacia_tween::TweenRepeat::restart(2).unwrap(),
                    },
                    ..Default::default()
                })
                .unwrap()
                .play(&mut world)
                .unwrap();
            for step in steps {
                runtime::advance(
                    &mut world,
                    step,
                    TweenClock::Scaled,
                    TweenUpdatePhase::Update,
                )
                .unwrap();
                assert!(runtime::dispatch(&mut world).is_empty());
            }
            assert_eq!(
                *calls.lock().unwrap(),
                if mode == TweenCycleMode::Restart {
                    vec![0, 1, 0, 1]
                } else {
                    vec![0, 1, 0]
                }
            );
        }
    }
}
