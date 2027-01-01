use super::outcomes::reported_outcome;
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{
    TweenCapacity, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenRepeat, TweenSettings,
    TweenStatistics, TweenTarget, TweenUpdatePhase,
};
use std::{
    future::Future,
    sync::{Arc, Mutex},
    task::{Context, Poll, Waker},
};

#[test]
fn rejected_steps_still_retire_canceled_and_invalid_roots() {
    for manual_convenience in [false, true] {
        let mut world = World::new();
        TweenPlugin::initialize(
            &mut world,
            TweenCapacity {
                tweens: 4,
                sequences: 4,
                timeline_nodes: 32,
                callbacks: 16,
                pending_notifications: 8,
            },
        )
        .unwrap();
        world.register_component::<Transform3D>("Transform");
        let settings = TweenSettings {
            clock: TweenClock::Manual,
            ..Default::default()
        };
        let blocker = acacia_tween::engine::clip_play(
            &TweenClip::delay(0.125)
                .unwrap()
                .append(acacia_tween::engine::clip_callback(|_| {
                    panic!("rejected step ran a marker")
                }))
                .unwrap()
                .with(TweenSettings {
                    repeat: TweenRepeat::restart(16).unwrap(),
                    ..settings.clone()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        let before = acacia_tween::engine::handle_get_snapshot(&blocker, &world).unwrap();
        let delivered = Arc::new(Mutex::new(Vec::new()));
        let mut handles = Vec::new();
        let mut waits = Vec::new();
        for outcome in [
            TweenOutcome::Canceled,
            TweenOutcome::TargetDestroyed,
            TweenOutcome::BindingInvalidated,
        ] {
            let entity = world.spawn();
            world.add_component(entity, Transform3D::identity());
            let handle = acacia_tween::engine::clip_play(
                &TweenClip::to(
                    TweenTarget::local_position_3d(entity).unwrap(),
                    acacia_core::Vector3::UNIT_X,
                    1.,
                    TweenSettings {
                        delay: 10.,
                        ..settings.clone()
                    },
                )
                .unwrap()
                .append(acacia_tween::engine::clip_callback(|_| {
                    panic!("invalid root ran a marker")
                }))
                .unwrap()
                .with(settings.clone())
                .unwrap(),
                &mut world,
            )
            .unwrap();
            let delivered = delivered.clone();
            waits.push(Box::pin(
                acacia_tween::engine::handle_wait_async(&handle, &mut world, None).unwrap(),
            ));
            acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, result| {
                assert_eq!(result.outcome, outcome);
                delivered.lock().unwrap().push(outcome);
            })
            .unwrap();
            if outcome != TweenOutcome::BindingInvalidated {
                acacia_tween::engine::handle_pause(&handle, &mut world).unwrap();
            }
            match outcome {
                TweenOutcome::Canceled => {
                    let token = acacia_tween::TweenCancellationToken::new();
                    token.cancel();
                    drop(acacia_tween::engine::handle_wait_async(&handle, &mut world, Some(&token)).unwrap());
                }
                TweenOutcome::TargetDestroyed => {
                    world.despawn(entity);
                }
                TweenOutcome::BindingInvalidated => {
                    world.remove_component::<Transform3D>(entity);
                }
                _ => unreachable!(),
            }
            handles.push((handle, outcome));
        }
        for attempt in 0..2 {
            let result = if manual_convenience {
                TweenPlugin::advance_manual(&mut world, 2.)
            } else {
                acacia_tween::runtime::advance(&mut world, 2., TweenClock::Manual, TweenUpdatePhase::Update)
            };
            assert_eq!(result, Err(TweenError::CapacityExceeded));
            assert_eq!(
                acacia_tween::engine::handle_get_snapshot(&blocker, &world).unwrap(),
                before
            );
            for (handle, outcome) in &handles {
                assert_eq!(reported_outcome(&mut world, handle), *outcome);
            }
            for (wait, (_, outcome)) in waits.iter_mut().zip(&handles) {
                assert!(
                    matches!(wait.as_mut().poll(&mut Context::from_waker(Waker::noop())), Poll::Ready(Some(result)) if result.outcome == *outcome)
                );
            }
            assert_eq!(
                TweenPlugin::get_statistics(&world).pending_notifications,
                if attempt == 0 { 6 } else { 0 }
            );
            let report = TweenPlugin::drain_callbacks(&mut world);
            assert!(report.failures.is_empty());
            assert_eq!(report.invoked, if attempt == 0 { 3 } else { 0 });
            assert_eq!(report.released, if attempt == 0 { 6 } else { 0 });
            assert_eq!(delivered.lock().unwrap().len(), 3);
        }
        acacia_tween::engine::handle_kill(&blocker, &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
    }
}
