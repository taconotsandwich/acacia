#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_ecs::World;
use acacia_tween::{
    TweenCapacity, TweenClip, TweenClock, TweenError, TweenOutcome, TweenPlugin, TweenRepeat,
    TweenSettings, TweenStatistics, TweenUpdatePhase,
};
use outcomes::reported_outcome;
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
    let handle = TweenClip::delay(1.).unwrap().play(&mut world).unwrap();
    handle
        .on_complete(&mut world, move |_| {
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
    handle.complete(&mut world).unwrap();
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (1, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 1);
    assert_eq!(
        TweenPlugin::get_statistics(&world),
        TweenStatistics::default()
    );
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
    let root = TweenClip::delay(1.).unwrap().play(&mut world).unwrap();
    assert_eq!(
        TweenClip::delay(1.).unwrap().play(&mut world).unwrap_err(),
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
        large.play(&mut world).unwrap_err(),
        TweenError::CapacityExceeded
    );
    let sequence = TweenClip::sequence()
        .append(TweenClip::callback(|_| {}))
        .unwrap()
        .play(&mut world)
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
    root.kill(&mut world).unwrap();
    sequence.kill(&mut world).unwrap();
    // Only the marker's release: neither root was observed.
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 1);
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(
        TweenPlugin::get_statistics(&world),
        TweenStatistics::default()
    );
    large.play(&mut world).unwrap();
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
        let handle = TweenClip::delay(1.).unwrap().play(&mut world).unwrap();
        handle
            .on_complete(&mut world, |_| panic!("old handler retained"))
            .unwrap();
        handle.on_complete(&mut world, |_| {}).unwrap();
        assert_eq!(
            handle.on_terminated(&mut world, |_, _| {}).unwrap_err(),
            TweenError::CapacityExceeded
        );
        assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
        if index % 2 == 0 {
            handle.complete(&mut world).unwrap();
        } else {
            handle.kill(&mut world).unwrap();
        }
        assert_eq!(TweenPlugin::get_statistics(&world).reserved_callbacks, 1);
        let report = TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(report.released, 1);
        assert!(report.failures.is_empty());
        assert_eq!(
            TweenPlugin::get_statistics(&world),
            TweenStatistics::default()
        );
        handle
            .on_complete(&mut world, |_| panic!("late callback"))
            .unwrap();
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
        .append(TweenClip::callback(move |_| {
            out.fetch_add(1, Ordering::Relaxed);
        }))
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(10).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    let before = handle.get_snapshot(&world).unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 10.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(handle.get_snapshot(&world).unwrap(), before);
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 0);
    TweenPlugin::advance_manual(&mut world, 3.).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 3);
    let at_three = handle.get_snapshot(&world).unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 1.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(handle.get_snapshot(&world).unwrap(), at_three);
    handle.kill(&mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 4);
    let report = TweenPlugin::drain_callbacks(&mut world);
    assert_eq!((report.invoked, report.released), (3, 1));
    assert_eq!(calls.load(Ordering::Relaxed), 3);
    assert_eq!(
        TweenPlugin::get_statistics(&world),
        TweenStatistics::default()
    );
}

#[test]
fn zero_duration_billion_callback_cycles_fail_without_iterating_them_all() {
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, capacity()).unwrap();
    let clip = TweenClip::callback(|_| panic!("overflow must not invoke"))
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(1_000_000_000).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = clip.play(&mut world).unwrap();
    let before = handle.get_snapshot(&world).unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 0.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        handle.complete(&mut world),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(handle.get_snapshot(&world).unwrap(), before);
    let report = TweenPlugin::reset(&mut world);
    assert_eq!(report.released, 1);
    assert_eq!(
        reported_outcome(&mut world, &handle),
        TweenOutcome::SessionReset
    );
    assert_eq!(
        TweenPlugin::get_statistics(&world),
        TweenStatistics::default()
    );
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
    let early = manual(TweenClip::delay(10.).unwrap())
        .with(TweenSettings {
            clock: TweenClock::Manual,
            update_phase: TweenUpdatePhase::EarlyUpdate,
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    let late = TweenClip::callback(|_| {})
        .with(TweenSettings {
            clock: TweenClock::Manual,
            update_phase: TweenUpdatePhase::LateUpdate,
            repeat: TweenRepeat::restart(4).unwrap(),
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 1.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(early.get_snapshot(&world).unwrap().elapsed, 0.);
    assert!(late.is_active(&world));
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
        clip = clip.insert(at, TweenClip::callback(|_| {})).unwrap();
    }
    let handle = clip
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::forever(acacia_tween::TweenCycleMode::Restart),
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    // Five cleanup records consume the entire queue. Completion must roll back
    // the finite settings used to sample the current leg when no marker fits.
    let before = handle.get_snapshot(&world).unwrap();
    assert_eq!(
        handle.complete(&mut world),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(handle.get_snapshot(&world).unwrap(), before);
    assert!(before.duration.is_infinite());
    TweenPlugin::advance_manual(&mut world, 0.125).unwrap();
    assert!(handle.get_snapshot(&world).unwrap().duration.is_infinite());
    handle.kill(&mut world).unwrap();
    assert_eq!(TweenPlugin::get_statistics(&world).pending_notifications, 4);
    TweenPlugin::drain_callbacks(&mut world);
    assert_eq!(
        TweenPlugin::get_statistics(&world),
        TweenStatistics::default()
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn overflow_does_not_write_unrelated_components_or_claim_their_targets() {
    use acacia_ecs::transform3d::LocalTransform3D;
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
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::identity());
    let handle = TweenClip::to(
        TweenTarget::local_position_3d(entity).unwrap(),
        glam::Vec3::X * 10.,
        1.,
        TweenSettings {
            clock: TweenClock::Manual,
            ..Default::default()
        },
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let burst = TweenClip::callback(|_| {})
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(3).unwrap(),
            ..Default::default()
        })
        .unwrap()
        .play(&mut world)
        .unwrap();
    assert_eq!(
        TweenPlugin::advance_manual(&mut world, 1.),
        Err(TweenError::CapacityExceeded)
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        glam::Vec3::ZERO
    );
    assert_eq!(handle.get_snapshot(&world).unwrap().elapsed, 0.);
    burst.kill(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    TweenPlugin::advance_manual(&mut world, 1.).unwrap();
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position,
        glam::Vec3::X * 10.
    );
}
