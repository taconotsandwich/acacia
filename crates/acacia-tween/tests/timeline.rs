#![cfg(feature = "dimension-3d")]

#[path = "support/outcomes.rs"]
mod outcomes;
use outcomes::{reported_outcome, settled};
use std::sync::{Arc, Mutex};

use acacia_core::Entity;
use acacia_ecs::{transform3d::LocalTransform3D, world::World};
use acacia_tween::{
    TweenClip, TweenClock, TweenCycleMode, TweenOutcome, TweenSettings, TweenTarget,
    TweenUpdatePhase,
    ease::EaseKind,
    runtime::{self, TweenRuntime},
};
use glam::Vec3;

fn world(capacity: u32) -> World {
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("LocalTransform3D");
    world.insert_resource(TweenRuntime::new(capacity));
    world
}

fn entity(world: &mut World) -> Entity {
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    entity
}

fn to(entity: Entity, x: f32, duration: f64) -> TweenClip {
    TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        Vec3::X * x,
        duration,
        TweenSettings::default(),
    )
    .unwrap()
}

fn tick(world: &mut World, delta: f64) {
    runtime::advance(world, delta, TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    assert!(runtime::dispatch(world).is_empty());
}

fn x(world: &World, entity: Entity) -> f32 {
    world
        .get_component::<LocalTransform3D>(entity)
        .unwrap()
        .position
        .x
}

#[test]
fn definitions_are_inert_and_appended_children_wait_for_their_start() {
    let mut world = world(4);
    let a = entity(&mut world);
    let b = entity(&mut world);
    let clip = TweenClip::sequence()
        .append(to(a, 10.0, 1.0))
        .unwrap()
        .append(to(b, 20.0, 1.0))
        .unwrap();
    tick(&mut world, 0.5);
    assert_eq!((x(&world, a), x(&world, b)), (0.0, 0.0));
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 0.5);
    assert_eq!((x(&world, a), x(&world, b)), (5.0, 0.0));
    tick(&mut world, 0.5);
    assert_eq!((x(&world, a), x(&world, b)), (10.0, 0.0));
    tick(&mut world, 0.5);
    assert_eq!(x(&world, b), 10.0);
    tick(&mut world, 0.5);
    assert_eq!(x(&world, b), 20.0);
    assert!(!handle.is_active(&world));
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::Completed
    );
}

#[test]
fn a_later_child_captures_the_previous_childs_endpoint_across_a_large_tick() {
    for steps in [vec![1.5], vec![0.25; 6]] {
        let mut world = world(4);
        let target = entity(&mut world);
        let clip = to(target, 10.0, 1.0).append(to(target, 20.0, 1.0)).unwrap();
        clip.play(&mut world).unwrap();
        for delta in steps {
            tick(&mut world, delta);
        }
        assert_eq!(x(&world, target), 15.0);
    }
}

#[test]
fn consecutive_intervals_consume_each_delta_once() {
    for steps in [vec![1.0], vec![0.25; 4]] {
        let mut world = world(4);
        let count = Arc::new(Mutex::new(0));
        let observed = count.clone();
        let clip = TweenClip::sequence()
            .append(TweenClip::delay(0.5).unwrap())
            .unwrap()
            .append(TweenClip::delay(0.5).unwrap())
            .unwrap()
            .append(TweenClip::callback(move |_| *observed.lock().unwrap() += 1))
            .unwrap();
        let handle = clip.play(&mut world).unwrap();
        let mut elapsed = 0.0;
        for delta in steps {
            elapsed += delta;
            tick(&mut world, delta);
            assert_eq!(handle.is_active(&world), elapsed < 1.0);
        }
        assert_eq!(*count.lock().unwrap(), 1);
    }
}

#[test]
fn joins_insertions_and_child_time_scale_share_one_playhead() {
    let mut world = world(8);
    let a = entity(&mut world);
    let b = entity(&mut world);
    let c = entity(&mut world);
    let fast = to(a, 10.0, 1.0)
        .with(TweenSettings {
            time_scale: 2.0,
            ..Default::default()
        })
        .unwrap();
    let clip = TweenClip::sequence()
        .append(fast)
        .unwrap()
        .append(to(b, 10.0, 1.0))
        .unwrap()
        .insert(0.25, to(c, 10.0, 1.0))
        .unwrap();
    assert_eq!(clip.duration(), 1.5);
    clip.play(&mut world).unwrap();
    tick(&mut world, 0.75);
    assert_eq!((x(&world, a), x(&world, b), x(&world, c)), (10.0, 2.5, 5.0));
}

#[test]
fn nested_cycles_preserve_callback_order_with_large_and_small_ticks() {
    for steps in [vec![1.0], vec![0.125; 8]] {
        let mut world = world(4);
        let events = Arc::new(Mutex::new(Vec::new()));
        let a = events.clone();
        let b = events.clone();
        let inner = TweenClip::sequence()
            .append(TweenClip::callback(move |_| a.lock().unwrap().push('A')))
            .unwrap()
            .append(TweenClip::delay(0.25).unwrap())
            .unwrap()
            .append(TweenClip::callback(move |_| b.lock().unwrap().push('B')))
            .unwrap()
            .with(TweenSettings {
                repeat: acacia_tween::TweenRepeat::restart(2).unwrap(),
                ..Default::default()
            })
            .unwrap();
        let clip = TweenClip::sequence()
            .append(inner)
            .unwrap()
            .with(TweenSettings {
                repeat: acacia_tween::TweenRepeat::restart(2).unwrap(),
                ..Default::default()
            })
            .unwrap();
        clip.play(&mut world).unwrap();
        for delta in steps {
            tick(&mut world, delta);
        }
        assert_eq!(
            *events.lock().unwrap(),
            ['A', 'B', 'A', 'B', 'A', 'B', 'A', 'B']
        );
    }
}

#[test]
fn callback_panics_do_not_strand_the_rest_of_a_native_batch() {
    let mut world = world(64);
    let count = Arc::new(Mutex::new(0));
    let mut clip = TweenClip::sequence();
    for i in 0..64 {
        let count = count.clone();
        clip = clip
            .append(TweenClip::callback(move |_| {
                *count.lock().unwrap() += 1;
                if i == 0 {
                    panic!("first callback");
                }
            }))
            .unwrap();
    }
    let handle = clip.play(&mut world).unwrap();
    runtime::advance(
        &mut world,
        0.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert_eq!(runtime::dispatch(&mut world).len(), 1);
    assert_eq!(*count.lock().unwrap(), 64);
    assert!(!handle.is_active(&world));
    assert!(runtime::dispatch(&mut world).is_empty());
}

#[test]
fn yoyo_and_rewind_have_distinct_asymmetric_easing() {
    for (mode, expected) in [(TweenCycleMode::Yoyo, 7.5), (TweenCycleMode::Rewind, 2.5)] {
        let mut world = world(4);
        let target = entity(&mut world);
        let clip = to(target, 10.0, 0.25)
            .with(TweenSettings {
                repeat: match mode {
                    TweenCycleMode::Yoyo => acacia_tween::TweenRepeat::yoyo(1).unwrap(),
                    TweenCycleMode::Rewind => acacia_tween::TweenRepeat::rewind(1).unwrap(),
                    _ => acacia_tween::TweenRepeat::restart(2).unwrap(),
                },
                ease: EaseKind::InQuad.into(),
                ..Default::default()
            })
            .unwrap();
        let handle = clip.play(&mut world).unwrap();
        let mut wait = handle.wait_async(&mut world, None).unwrap();
        tick(&mut world, 0.375);
        assert_eq!(x(&world, target), expected);
        tick(&mut world, 0.125);
        assert_eq!(x(&world, target), 0.0);
        assert_eq!(settled(&mut wait).completed_cycles, 2);
    }
}

#[test]
fn replacement_activates_on_update_and_retired_handles_keep_their_result() {
    let mut world = world(2);
    let target = entity(&mut world);
    let first = to(target, 10.0, 1.0).play(&mut world).unwrap();
    let second = to(target, 20.0, 1.0).play(&mut world).unwrap();
    assert!(first.is_active(&world));
    tick(&mut world, 0.);
    assert_eq!(reported_outcome(&mut world, &first), TweenOutcome::Replaced);
    first.kill(&mut world).unwrap();
    assert!(second.is_active(&world));
    tick(&mut world, 1.0);
    assert_eq!(x(&world, target), 20.0);
}

#[test]
fn seeking_uses_cached_starts_and_does_not_recapture_from_the_current_pose() {
    let mut world = world(4);
    let target = entity(&mut world);
    let clip = to(target, 10.0, 1.0).append(to(target, 20.0, 1.0)).unwrap();
    let handle = clip.play(&mut world).unwrap();
    tick(&mut world, 1.5);
    assert_eq!(x(&world, target), 15.0);
    handle.seek(&mut world, 0.5).unwrap();
    assert_eq!(x(&world, target), 5.0);
    tick(&mut world, 0.5);
    assert_eq!(x(&world, target), 10.0);
}

#[test]
fn retirement_notifies_waiters_before_dispatch_and_isolates_observer_panics() {
    use std::{
        future::Future,
        pin::pin,
        task::{Context, Poll, Waker},
    };
    let mut world = world(1);
    let target = entity(&mut world);
    let calls = Arc::new(Mutex::new(0));
    let handle = to(target, 1.0, 1.0).play(&mut world).unwrap();
    handle
        .on_complete(&mut world, |_| panic!("completion"))
        .unwrap();
    let observed = calls.clone();
    handle
        .on_terminated(&mut world, move |_, result| {
            assert_eq!(result.outcome, TweenOutcome::Completed);
            *observed.lock().unwrap() += 1;
        })
        .unwrap();
    let mut wait = pin!(handle.wait_async(&mut world, None).unwrap());
    let mut context = Context::from_waker(Waker::noop());
    assert!(wait.as_mut().poll(&mut context).is_pending());
    runtime::advance(
        &mut world,
        1.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert!(
        matches!(wait.as_mut().poll(&mut context), Poll::Ready(Some(result)) if result.outcome == TweenOutcome::Completed)
    );
    assert_eq!(runtime::dispatch(&mut world).len(), 1);
    assert_eq!(*calls.lock().unwrap(), 1);
    assert!(runtime::dispatch(&mut world).is_empty());
}

#[test]
fn reset_rejects_reentrant_creation_and_paused_cancellation_is_prompt() {
    let mut world = world(1);
    let target = entity(&mut world);
    let handle = to(target, 1.0, 1.0).play(&mut world).unwrap();
    handle
        .on_terminated(&mut world, move |world, result| {
            assert_eq!(result.outcome, TweenOutcome::SessionReset);
            assert_eq!(
                to(target, 2.0, 1.0).play(world).unwrap_err(),
                acacia_tween::TweenError::SessionResetInProgress
            );
        })
        .unwrap();
    let report = acacia_tween::TweenPlugin::reset(&mut world);
    assert!(report.failures.is_empty());
    assert_eq!(report.invoked, 1);
    let fresh = to(target, 2., 1.).play(&mut world).unwrap();
    assert!(fresh.is_active(&world));
    fresh.pause(&mut world).unwrap();
    let token = acacia_tween::TweenCancellationToken::new();
    token.cancel();
    drop(fresh.wait_async(&mut world, Some(&token)).unwrap());
    tick(&mut world, 0.0);
    assert_eq!(reported_outcome(&mut world, &fresh), TweenOutcome::Canceled);
}

#[test]
fn invalid_targets_are_reaped_before_pause_and_delay_checks() {
    for paused in [true, false] {
        let mut world = world(1);
        let target = entity(&mut world);
        let handle = to(target, 1.0, 1.0)
            .with(TweenSettings {
                delay: 20.0,
                ..Default::default()
            })
            .unwrap()
            .play(&mut world)
            .unwrap();
        if paused {
            handle.pause(&mut world).unwrap();
        }
        world.remove_component::<LocalTransform3D>(target);
        tick(&mut world, 0.0);
        assert_eq!(
            reported_outcome(&mut world, &handle),
            TweenOutcome::BindingInvalidated
        );
    }
}

#[test]
fn independent_marker_order_uses_frame_time_when_roots_end_at_different_times() {
    let mut world = world(2);
    let calls = Arc::new(Mutex::new(Vec::new()));
    for (at, tail, id) in [(0.4, 0.1, 1), (0.6, 0.4, 2)] {
        let calls = calls.clone();
        TweenClip::delay(at)
            .unwrap()
            .append(TweenClip::callback(move |_| calls.lock().unwrap().push(id)))
            .unwrap()
            .append(TweenClip::delay(tail).unwrap())
            .unwrap()
            .play(&mut world)
            .unwrap();
    }
    tick(&mut world, 1.0);
    assert_eq!(*calls.lock().unwrap(), vec![1, 2]);
}
