use super::outcomes::reported_outcome;
use acacia_ecs::World;
use acacia_tween::{
    TweenCapacity, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenRepeat, TweenSettings,
    TweenStatistics, TweenUpdatePhase,
};
use std::sync::{
    Arc,
    atomic::{AtomicUsize, Ordering},
};

fn capacity() -> TweenCapacity {
    TweenCapacity {
        tweens: 2,
        sequences: 2,
        timeline_nodes: 16,
        callbacks: 4,
        pending_notifications: 16,
    }
}
fn manual(clip: TweenClip) -> TweenClip {
    clip.with(TweenSettings {
        clock: TweenClock::Manual,
        ..Default::default()
    })
    .unwrap()
}

#[test]
fn repeated_initialization_preserves_state_and_rejects_mismatches() {
    let mut world = World::new();
    let capacity = capacity();
    TweenPlugin::initialize(&mut world, capacity).unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let out = calls.clone();
    let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap();
    acacia_tween::engine::handle_on_complete(&handle, &mut world, move |_| {
        out.fetch_add(1, Ordering::Relaxed);
    })
    .unwrap();
    TweenPlugin::initialize(&mut world, capacity).unwrap();
    assert_eq!(
        TweenPlugin::initialize(
            &mut world,
            TweenCapacity {
                callbacks: 5,
                ..capacity
            }
        ),
        Err(TweenError::InitializationMismatch)
    );
    acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
}

#[test]
fn root_node_and_registration_limits_are_independent_and_reusable() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            tweens: 1,
            sequences: 1,
            timeline_nodes: 4,
            ..capacity()
        },
    )
    .unwrap();
    let root = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap();
    assert_eq!(
        acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap_err(),
        TweenError::CapacityExceeded
    );
    let large = TweenClip::sequence()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap();
    assert_eq!(
        acacia_tween::engine::clip_play(&large, &mut world).unwrap_err(),
        TweenError::CapacityExceeded
    );
    let sequence = acacia_tween::engine::clip_play(
        &TweenClip::sequence()
            .append(acacia_tween::engine::clip_callback(|_| {}))
            .unwrap(),
        &mut world,
    )
    .unwrap();
    assert_eq!(
        TweenPlugin::get_statistics(&world),
        TweenStatistics {
            live_tweens: 1,
            live_sequences: 1,
            reserved_callbacks: 1,
            pending_notifications: 0,
        }
    );
    acacia_tween::engine::handle_kill(&root, &mut world).unwrap();
    acacia_tween::engine::handle_kill(&sequence, &mut world).unwrap();
    // Only the marker's release: neither root was observed.
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 1);
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
    acacia_tween::engine::clip_play(&large, &mut world).unwrap();
}

#[test]
fn replacing_a_handler_needs_no_spare_callback_reservation() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            callbacks: 1,
            ..capacity()
        },
    )
    .unwrap();
    for index in 0..2048 {
        let handle = acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| panic!("old handler retained")).unwrap();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| {}).unwrap();
        assert_eq!(
            acacia_tween::engine::handle_on_terminated(&handle, &mut world, |_, _| {}).unwrap_err(),
            TweenError::CapacityExceeded
        );
        assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
        if index % 2 == 0 {
            acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
        } else {
            acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
        }
        assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
        let report = TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(report.released, 1);
        assert!(report.failures.is_empty());
        assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| panic!("late callback")).unwrap();
        assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 0);
    }
}

#[test]
fn notification_overflow_is_atomic_and_cleanup_remains_available() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            pending_notifications: 5,
            ..capacity()
        },
    )
    .unwrap();
    let calls = Arc::new(AtomicUsize::new(0));
    let out = calls.clone();
    let clip = TweenClip::sequence()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap()
        .append(acacia_tween::engine::clip_callback(move |_| {
            out.fetch_add(1, Ordering::Relaxed);
        }))
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(10).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    let before = acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 10.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap(),
        before
    );
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
    TweenPlugin::advance_manual(&mut world, 3.).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 3);
    let at_three = acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 1.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap(),
        at_three
    );
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 4);
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (3, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
}

#[test]
fn zero_duration_billion_callback_cycles_fail_without_iterating_them_all() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, capacity()).unwrap();
    let clip = acacia_tween::engine::clip_callback(|_| panic!("overflow must not invoke"))
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(1_000_000_000).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    let before = acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 0.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        acacia_tween::engine::handle_complete(&handle, &mut world),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap(),
        before
    );
    let report = TweenPlugin::reset(&mut world);
    assert_eq!(report.released, 1);
    assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::SessionReset);
    assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
}

#[test]
fn manual_preflight_covers_all_phases_before_advancing_any() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            pending_notifications: 6,
            ..capacity()
        },
    )
    .unwrap();
    let early = acacia_tween::engine::clip_play(
        &manual(TweenClip::delay(10.).unwrap())
            .with(TweenSettings {
                clock: TweenClock::Manual,
                update_phase: TweenUpdatePhase::EarlyUpdate,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let late = acacia_tween::engine::clip_play(
        &acacia_tween::engine::clip_callback(|_| {})
            .with(TweenSettings {
                clock: TweenClock::Manual,
                update_phase: TweenUpdatePhase::LateUpdate,
                repeat: TweenRepeat::restart(4).unwrap(),
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 1.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&early, &world)
            .unwrap()
            .elapsed,
        0.
    );
    assert!(acacia_tween::engine::handle_is_active(&late, &world));
}

#[test]
fn failed_forced_completion_restores_infinite_settings_and_marker_cursor() {
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            pending_notifications: 5,
            ..capacity()
        },
    )
    .unwrap();
    let mut clip = TweenClip::sequence();
    for at in [0.25, 0.5, 0.75, 1.] {
        clip = clip.insert(at, acacia_tween::engine::clip_callback(|_| {})).unwrap();
    }
    let handle = acacia_tween::engine::clip_play(
        &clip
            .with(TweenSettings {
                clock: TweenClock::Manual,
                repeat: TweenRepeat::forever(acacia_tween::TweenCycleMode::Restart),
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    // Five cleanup records consume the entire queue. Completion must roll back
    // the finite settings used to sample the current leg when no marker fits.
    let before = acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap();
    assert_eq!(
        acacia_tween::engine::handle_complete(&handle, &mut world),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world).unwrap(),
        before
    );
    assert!(before.duration.is_infinite());
    TweenPlugin::advance_manual(&mut world, 0.125).unwrap();
    assert!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world)
            .unwrap()
            .duration
            .is_infinite()
    );
    acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 4);
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(TweenPlugin::get_statistics(&world), TweenStatistics::default());
}

#[cfg(feature = "dimension-3d")]
#[test]
fn overflow_does_not_write_unrelated_components_or_claim_their_targets() {
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::TweenTarget;
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            pending_notifications: 5,
            ..capacity()
        },
    )
    .unwrap();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::identity());
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            acacia_core::Vector3::UNIT_X * 10.,
            1.,
            TweenSettings {
                clock: TweenClock::Manual,
                ..Default::default()
            },
        )
        .unwrap(),
        &mut world,
    )
    .unwrap();
    let burst = acacia_tween::engine::clip_play(
        &acacia_tween::engine::clip_callback(|_| {})
            .with(TweenSettings {
                clock: TweenClock::Manual,
                repeat: TweenRepeat::restart(3).unwrap(),
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 1.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position(),
        acacia_core::Vector3::ZERO
    );
    assert_eq!(
        acacia_tween::engine::handle_get_snapshot(&handle, &world)
            .unwrap()
            .elapsed,
        0.
    );
    acacia_tween::engine::handle_kill(&burst, &mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    TweenPlugin::advance_manual(&mut world, 1.).unwrap();
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position(),
        acacia_core::Vector3::UNIT_X * 10.
    );
}
