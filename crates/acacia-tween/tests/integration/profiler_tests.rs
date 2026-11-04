use crate::outcomes::reported_outcome;
use acacia_ecs::{World, transform3d::LocalTransform3D};
use acacia_tween::{
    TweenCapacity, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenRepeat,
    TweenSettings, TweenTarget, TweenUpdatePhase, runtime,
};

#[test]
fn native_timeline_profiles_numeric_counts_without_changing_lifecycle() {
    let _ = acacia_profiler::scope::take_spans();
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 4).unwrap();
    let handle = TweenClip::delay(1.0).unwrap().play(&mut world).unwrap();
    runtime::advance(
        &mut world,
        1.0,
        TweenClock::Scaled,
        TweenUpdatePhase::Update,
    )
    .unwrap();
    assert!(!handle.is_active(&world));
    let spans = acacia_profiler::scope::take_spans();
    assert!(spans.iter().any(|s| s.name == "tween_timeline"));
    assert!(spans.iter().any(|s| s.name == "tween_playbacks=0"));
    assert!(spans.iter().any(|s| s.name == "tween_retirements=1"));
}

#[test]
fn maintenance_and_rejection_are_included_in_total_advance_measurements() {
    for manual_convenience in [false, true] {
        for rejected in [false, true] {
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
            world.register_component::<LocalTransform3D>("Transform");
            let settings = TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            };
            let healthy = TweenClip::delay(0.125)
                .unwrap()
                .append(TweenClip::callback(|_| panic!("unexpected marker")))
                .unwrap()
                .with(TweenSettings {
                    repeat: TweenRepeat::restart(16).unwrap(),
                    ..settings.clone()
                })
                .unwrap()
                .play(&mut world)
                .unwrap();
            let before = healthy.get_snapshot(&world).unwrap();
            let mut retired = Vec::new();
            for outcome in [
                TweenOutcome::Canceled,
                TweenOutcome::TargetDestroyed,
                TweenOutcome::BindingInvalidated,
            ] {
                let entity = world.spawn();
                world.add_component(entity, LocalTransform3D::identity());
                let handle = TweenClip::to(
                    TweenTarget::local_position_3d(entity).unwrap(),
                    glam::Vec3::X,
                    1.,
                    TweenSettings {
                        delay: 10.,
                        ..settings.clone()
                    },
                )
                .unwrap()
                .play(&mut world)
                .unwrap();
                handle.pause(&mut world).unwrap();
                match outcome {
                    TweenOutcome::Canceled => {
                        let token = acacia_tween::TweenCancellationToken::new();
                        token.cancel();
                        drop(handle.wait_async(&mut world, Some(&token)).unwrap());
                    }
                    TweenOutcome::TargetDestroyed => {
                        world.despawn(entity);
                    }
                    TweenOutcome::BindingInvalidated => {
                        world.remove_component::<LocalTransform3D>(entity);
                    }
                    _ => unreachable!(),
                }
                retired.push((handle, outcome));
            }
            let _ = acacia_profiler::scope::take_spans();
            acacia_profiler::scope::set_frame_origin(std::time::Instant::now());
            let delta = if rejected { 2. } else { 0. };
            let result = if manual_convenience {
                TweenPlugin::advance_manual(&mut world, delta)
            } else {
                runtime::advance(
                    &mut world,
                    delta,
                    TweenClock::Manual,
                    TweenUpdatePhase::Update,
                )
            };
            assert_eq!(
                result,
                if rejected {
                    Err(TweenError::CapacityExceeded)
                } else {
                    Ok(())
                }
            );
            if rejected {
                assert_eq!(healthy.get_snapshot(&world).unwrap(), before);
            }
            for (handle, outcome) in retired {
                assert_eq!(reported_outcome(&mut world, &handle), outcome);
            }
            let spans = acacia_profiler::scope::take_spans();
            for name in ["tween_timeline", "tween_playbacks=1", "tween_retirements=3"] {
                assert_eq!(
                    spans.iter().filter(|span| span.name == name).count(),
                    1,
                    "{name}"
                );
            }
            let total = spans
                .iter()
                .find(|span| span.name == "tween_timeline")
                .unwrap();
            for name in ["tween_maintenance", "tween_preflight"] {
                let stages: Vec<_> = spans.iter().filter(|span| span.name == name).collect();
                assert!(!stages.is_empty(), "{name}");
                for stage in stages {
                    assert!(stage.depth > total.depth);
                    assert!(stage.start_us >= total.start_us);
                    assert!(
                        stage.start_us + stage.duration_us <= total.start_us + total.duration_us
                    );
                }
            }
        }
    }
}
