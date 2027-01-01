#[cfg(feature = "dimension-3d")]
use super::outcomes::reported_outcome;
use acacia_ecs::World;
use acacia_tween::*;

#[test]
fn callback_delivery_does_not_advance_the_hosts_ecs_event_epoch() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 2).unwrap();
    for _ in 0..32 {
        acacia_tween::engine::handle_complete(
            &acacia_tween::engine::clip_play(&TweenClip::delay(0.).unwrap(), &mut world).unwrap(),
            &mut world,
        )
        .unwrap();
        assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
    }
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
    assert!(world.read_events::<TweenCompleted>().unwrap().is_empty());
    assert!(world.read_events::<TweenTerminated>().unwrap().is_empty());
    world.swap_events();
    assert_eq!(world.read_events::<TweenCompleted>().unwrap().len(), 32);
    assert_eq!(world.read_events::<TweenTerminated>().unwrap().len(), 32);
    world.swap_events();
    assert!(world.read_events::<TweenCompleted>().unwrap().is_empty());
    assert!(world.read_events::<TweenTerminated>().unwrap().is_empty());
}

#[cfg(feature = "dimension-3d")]
mod targets {
    use super::*;
    use acacia_core::Vector3;
    use acacia_ecs::transform3d::Transform3D;

    fn world() -> (World, acacia_core::Entity) {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        (world, entity)
    }

    #[test]
    fn marker_side_effects_follow_dispatch_boundaries_not_capture_timestamps() {
        for (steps, expected) in [(vec![1.], 10.), (vec![0.25; 4], 15.)] {
            let (mut world, entity) = world();
            let child = TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                Vector3::UNIT_X * 20.,
                1.,
                Default::default(),
            )
            .unwrap();
            acacia_tween::engine::clip_play(
                &TweenClip::delay(0.25)
                    .unwrap()
                    .append(acacia_tween::engine::clip_callback(move |world| {
                        world
                            .get_component_mut::<Transform3D>(entity)
                            .unwrap()
                            .set_local_position(Vector3::UNIT_X * 10.);
                    }))
                    .unwrap()
                    .append(TweenClip::delay(0.25).unwrap())
                    .unwrap()
                    .append(child)
                    .unwrap()
                    .with(TweenSettings {
                        clock: TweenClock::Manual,
                        ..Default::default()
                    })
                    .unwrap(),
                &mut world,
            )
            .unwrap();
            for delta in steps {
                TweenPlugin::advance_manual(&mut world, delta).unwrap();
                assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
            }
            assert_eq!(
                world.get_component::<Transform3D>(entity).unwrap().local_position().x,
                expected
            );
        }
    }

    #[test]
    fn root_clock_phase_and_conflict_policy_govern_child_settings() {
        let (mut world, entity) = world();
        let target = TweenTarget::local_position_3d(entity).unwrap();
        let old = acacia_tween::engine::clip_play(
            &TweenClip::to(target.clone(), Vector3::UNIT_X * 5., 2., Default::default()).unwrap(),
            &mut world,
        )
        .unwrap();
        runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        let child = TweenClip::to(
            target,
            Vector3::UNIT_X * 10.,
            1.,
            TweenSettings {
                clock: TweenClock::REAL,
                update_phase: TweenUpdatePhase::EarlyUpdate,
                conflict: TweenConflictPolicy::Reject,
                ..Default::default()
            },
        )
        .unwrap();
        let root = acacia_tween::engine::clip_play(
            &TweenClip::sequence()
                .append(child)
                .unwrap()
                .with(TweenSettings {
                    clock: TweenClock::Manual,
                    update_phase: TweenUpdatePhase::LateUpdate,
                    conflict: TweenConflictPolicy::Replace,
                    ..Default::default()
                })
                .unwrap(),
            &mut world,
        )
        .unwrap();
        runtime::advance(&mut world, 0.5, TweenClock::REAL, TweenUpdatePhase::EarlyUpdate).unwrap();
        runtime::advance(&mut world, 0.5, TweenClock::Manual, TweenUpdatePhase::Update).unwrap();
        assert_eq!(
            acacia_tween::engine::handle_get_snapshot(&root, &world)
                .unwrap()
                .elapsed,
            0.
        );
        assert!(acacia_tween::engine::handle_is_active(&old, &world));
        runtime::advance(&mut world, 0.5, TweenClock::Manual, TweenUpdatePhase::LateUpdate).unwrap();
        assert_eq!(reported_outcome(&mut world, &old), TweenOutcome::Replaced);
        assert_eq!(
            acacia_tween::engine::handle_get_snapshot(&root, &world)
                .unwrap()
                .elapsed,
            0.5
        );
        assert_eq!(
            world.get_component::<Transform3D>(entity).unwrap().local_position().x,
            5.
        );
    }
}
