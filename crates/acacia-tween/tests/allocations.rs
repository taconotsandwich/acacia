#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
#[cfg(feature = "dimension-3d")]
use acacia_core::Vector3;
use acacia_ecs::world::World;
use acacia_tween::{TweenClock, TweenPlugin, TweenUpdatePhase, runtime};
#[cfg(feature = "dimension-3d")]
use outcomes::reported_outcome;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[cfg(feature = "dimension-3d")]
#[test]
fn indexed_replacement_burst_deduplicates_writers_without_allocations() {
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::{TweenClip, TweenConflictPolicy, TweenOutcome, TweenSettings, TweenTarget};
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, 1024).unwrap();
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    let clip = TweenClip::to(
        TweenTarget::local_rotation_3d(entity).unwrap(),
        acacia_core::Quaternion::create_from_axis_angle(Vector3::UNIT_X, 1.),
        1.,
        TweenSettings {
            conflict: TweenConflictPolicy::Coexist,
            ..Default::default()
        },
    )
    .unwrap();
    let handles: Vec<_> = (0..512)
        .map(|_| acacia_tween::engine::clip_play(&clip, &mut world).unwrap())
        .collect();
    runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
    let incoming = acacia_tween::engine::clip_play(&clip.with(Default::default()).unwrap(), &mut world).unwrap();
    let (_, allocations) = allocations_during(|| {
        runtime::advance(&mut world, 0., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
    });
    assert_eq!(allocations, 0);
    assert!(acacia_tween::engine::handle_is_active(&incoming, &world));
    for handle in handles {
        assert_eq!(reported_outcome(&mut world, &handle), TweenOutcome::Replaced);
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_one_shot_sequence_starts_on_the_storage_of_the_last_one() {
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::engine::WorldTween;
    use acacia_tween::{TweenHandle, TweenTarget};
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    TweenPlugin::initialize(&mut world, 16).unwrap();
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    let start = |world: &mut World| -> TweenHandle {
        WorldTween::sequence(world)
            .unwrap()
            .join(
                TweenTarget::local_position_3d(entity).unwrap(),
                acacia_core::Vector3::UNIT_X,
                1.,
                Default::default(),
            )
            .unwrap()
            .join(
                TweenTarget::local_scale_3d(entity).unwrap(),
                acacia_core::Vector3::ONE,
                1.,
                Default::default(),
            )
            .unwrap()
            .play()
            .unwrap()
    };
    acacia_tween::engine::handle_kill(&start(&mut world), &mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    let (handle, allocations) = allocations_during(|| start(&mut world));
    assert_eq!(allocations, 0);
    assert!(acacia_tween::engine::handle_is_active(&handle, &world));
}

#[cfg(feature = "audio")]
#[test]
fn audio_target_updates_and_completion_allocate_nothing() {
    use acacia_audio::{
        AudioClip, AudioMixerSettings, AudioPlayOptions,
        engine::{AudioClipInternal as _, AudioState},
    };
    use acacia_tween::{TweenClip, TweenTarget};
    let mut world = World::new();
    let (sender, receiver) = crossbeam_channel::bounded(4096);
    let mut audio = AudioState::new(sender, &AudioMixerSettings::default()).into_audio();
    let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = audio.play(&clip, &AudioPlayOptions::default()).unwrap();
    world.insert_resource(audio);
    let handle = acacia_tween::engine::clip_play(
        &TweenClip::to(TweenTarget::audio_volume(voice), 0., 1., Default::default()).unwrap(),
        &mut world,
    )
    .unwrap();
    receiver.try_iter().for_each(drop);
    let (_, allocations) = allocations_during(|| {
        for _ in 0..128 {
            runtime::advance(&mut world, 1. / 128., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
            receiver.try_iter().for_each(drop);
        }
    });
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(allocations, 0);
}

#[test]
fn bounded_repeat_delivery_and_overflow_preflight_allocate_nothing() {
    use acacia_tween::{TweenCapacity, TweenClip, TweenError, TweenRepeat, TweenSettings};
    let mut world = World::new();
    TweenPlugin::initialize(
        &mut world,
        TweenCapacity {
            tweens: 0,
            sequences: 1,
            timeline_nodes: 4,
            callbacks: 1,
            pending_notifications: 300,
        },
    )
    .unwrap();
    let clip = TweenClip::delay(1.)
        .unwrap()
        .append(acacia_tween::engine::clip_callback(|_| {}))
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(256).unwrap(),
            ..Default::default()
        })
        .unwrap();
    acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    let (_, allocations) = allocations_during(|| {
        TweenPlugin::advance_manual(&mut world, 256.).unwrap();
        let report = TweenPlugin::drain_callbacks(&mut world);
        assert_eq!((report.invoked, report.released), (256, 1));
    });
    assert_eq!(allocations, 0);
    let clip = clip
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(1_000_000_000).unwrap(),
            ..Default::default()
        })
        .unwrap();
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    let (_, allocations) = allocations_during(|| {
        assert_eq!(
            TweenPlugin::advance_manual(&mut world, 1e9),
            Err(TweenError::CapacityExceeded)
        );
        assert_eq!(
            acacia_tween::engine::handle_complete(&handle, &mut world),
            Err(TweenError::CapacityExceeded)
        );
        acacia_tween::engine::handle_kill(&handle, &mut world).unwrap();
        assert_eq!(TweenPlugin::drain_callbacks(&mut world).released, 1);
    });
    assert_eq!(allocations, 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn eased_sequence_capture_and_callback_mapping_allocate_nothing_during_ticks() {
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::{Ease, TweenClip, TweenSettings, TweenTarget};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut world = World::new();
    world.register_component::<Transform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, Transform3D::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut clip = TweenClip::sequence()
        .append(
            TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                acacia_core::Vector3::UNIT_X * 10.,
                1.,
                Default::default(),
            )
            .unwrap(),
        )
        .unwrap();
    for time in [0., 0.25, 0.5, 0.75, 1.] {
        let calls = calls.clone();
        clip = clip
            .insert(
                time,
                acacia_tween::engine::clip_callback(move |_| {
                    calls.fetch_add(1, Ordering::Relaxed);
                }),
            )
            .unwrap();
    }
    acacia_tween::engine::clip_play(
        &clip
            .with(TweenSettings {
                ease: Ease::InQuad,
                ..Default::default()
            })
            .unwrap(),
        &mut world,
    )
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..16 {
            runtime::advance(&mut world, 0.0625, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
            assert!(runtime::dispatch(&mut world).is_empty());
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(calls.load(Ordering::Relaxed), 5);
    assert_eq!(
        world.get_component::<Transform3D>(entity).unwrap().local_position().x,
        10.
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn nested_incremental_group_sampling_uses_provisioned_write_storage() {
    use acacia_ecs::{hierarchy::Parent, transform3d::Transform3D};
    use acacia_tween::{TweenClip, TweenRepeat, TweenSettings, TweenTarget};
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<Transform3D>("Transform");
    let parent = world.spawn();
    world.add_component(parent, Transform3D::default());
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(child, Transform3D::default());
    let mut clip = TweenClip::to(
        TweenTarget::world_position_3d(child).unwrap(),
        acacia_core::Vector3::UNIT_X * 2.,
        1.,
        Default::default(),
    )
    .unwrap()
    .join(
        TweenClip::to(
            TweenTarget::local_position_3d(parent).unwrap(),
            acacia_core::Vector3::UNIT_X,
            1.,
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap();
    for _ in 0..3 {
        clip = TweenClip::sequence()
            .append(clip)
            .unwrap()
            .with(TweenSettings {
                repeat: TweenRepeat::incremental(2).unwrap(),
                ..Default::default()
            })
            .unwrap();
    }
    let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..32 {
            runtime::advance(&mut world, 0.25, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        }
        runtime::dispatch(&mut world);
    });
    assert_eq!(allocations, 0);
    assert!(!acacia_tween::engine::handle_is_active(&handle, &world));
    assert_eq!(
        world.get_component::<Transform3D>(parent).unwrap().local_position().x,
        8.
    );
    assert_eq!(
        world.get_component::<Transform3D>(child).unwrap().local_position().x,
        8.
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn first_mass_completion_and_kill_with_callbacks_use_provisioned_storage() {
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::engine::WorldTween;
    use acacia_tween::{TweenClip, TweenConflictPolicy, TweenSettings, TweenTarget};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    for kill in [false, true] {
        let mut world = World::new();
        world.register_component::<Transform3D>("Transform");
        TweenPlugin::initialize(&mut world, 1024).unwrap();
        let entity = world.spawn();
        world.add_component(entity, Transform3D::default());
        let markers = Arc::new(AtomicUsize::new(0));
        let terminations = Arc::new(AtomicUsize::new(0));
        let marker = markers.clone();
        let clip = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            acacia_core::Vector3::ONE,
            1.,
            TweenSettings::default(),
        )
        .unwrap()
        .append(acacia_tween::engine::clip_callback(move |_| {
            marker.fetch_add(1, Ordering::Relaxed);
        }))
        .unwrap()
        .with(TweenSettings {
            conflict: TweenConflictPolicy::Coexist,
            ..Default::default()
        })
        .unwrap();
        for wave in 1..=2 {
            for _ in 0..1024 {
                let ended = terminations.clone();
                let handle = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
                acacia_tween::engine::handle_on_terminated(&handle, &mut world, move |_, _| {
                    ended.fetch_add(1, Ordering::Relaxed);
                })
                .unwrap();
            }
            let (_, allocations) = allocations_during(|| {
                if kill {
                    WorldTween::kill_all(&mut world, entity);
                } else {
                    runtime::advance(&mut world, 1., TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
                }
                assert!(runtime::dispatch(&mut world).is_empty());
            });
            assert_eq!(allocations, 0, "kill={kill}, wave={wave}");
            assert_eq!(terminations.load(Ordering::Relaxed), 1024 * wave);
            assert_eq!(markers.load(Ordering::Relaxed), if kill { 0 } else { 1024 * wave });
            assert_eq!(WorldTween::active_count(&world), 0);
            world.swap_events();
        }
    }
}

#[test]
fn empty_ticks_preserve_resource_allocations() {
    #[cfg(feature = "profiler")]
    acacia_profiler::scope::reserve(4, 300);
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 4096).unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..100 {
            runtime::advance(&mut world, 0.016, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
        }
    });
    assert_eq!(allocations, 0, "empty updates must not re-box resources");
}

#[cfg(feature = "dimension-3d")]
#[test]
fn native_timeline_steady_updates_allocate_nothing_at_sparse_and_dense_occupancy() {
    use acacia_core::Vector3;
    use acacia_ecs::transform3d::Transform3D;
    use acacia_tween::{TweenClip, TweenClock, TweenSettings, TweenTarget, TweenUpdatePhase, runtime};
    for capacity in [64, 65_536] {
        for live in [0, 1, 32, 33] {
            let mut world = World::new();
            world.register_component::<Transform3D>("Transform3D");
            world.insert_resource(acacia_tween::engine::tween_new(capacity));
            for _ in 0..live {
                let entity = world.spawn();
                world.add_component(entity, Transform3D::identity());
                acacia_tween::engine::clip_play(
                    &TweenClip::to(
                        TweenTarget::local_position_3d(entity).unwrap(),
                        Vector3::ONE,
                        1000.0,
                        TweenSettings::default(),
                    )
                    .unwrap(),
                    &mut world,
                )
                .unwrap();
            }
            // Includes first activation/start capture, rather than warming it away.
            let (_, allocations) = allocations_during(|| {
                for _ in 0..100 {
                    runtime::advance(&mut world, 0.016, TweenClock::GAME, TweenUpdatePhase::Update).unwrap();
                    assert!(runtime::dispatch(&mut world).is_empty());
                }
            });
            assert_eq!(allocations, 0, "capacity={capacity}, live={live}");
        }
    }
}

#[test]
fn snapshots_copy_into_caller_storage_without_allocating() {
    use acacia_tween::{TweenClip, TweenSnapshot};
    let mut world = World::new();
    for _ in 0..130 {
        acacia_tween::engine::clip_play(&TweenClip::delay(1.).unwrap(), &mut world).unwrap();
    }
    let mut output = [TweenSnapshot::default(); 130];
    let (written, allocations) = allocations_during(|| TweenPlugin::copy_snapshots(&world, &mut output));
    assert_eq!(written, 130);
    assert_eq!(allocations, 0);
}

#[test]
fn successful_dispatch_reports_need_no_report_allocations() {
    let mut world = World::new();
    for _ in 0..64 {
        let handle = acacia_tween::engine::clip_play(&acacia_tween::engine::clip_callback(|_| {}), &mut world).unwrap();
        acacia_tween::engine::handle_on_complete(&handle, &mut world, |_| {}).unwrap();
        acacia_tween::engine::handle_on_terminated(&handle, &mut world, |_, _| {}).unwrap();
        acacia_tween::engine::handle_complete(&handle, &mut world).unwrap();
    }
    let (report, allocations) = allocations_during(|| TweenPlugin::drain_callbacks(&mut world));
    assert_eq!((report.invoked, report.released), (192, 192));
    assert!(report.failures.is_empty());
    assert_eq!(allocations, 0);
}

#[test]
fn retired_callback_box_is_reused_without_allocating() {
    use acacia_tween::TweenClip;
    let mut world = World::new();
    TweenPlugin::initialize(&mut world, 4).unwrap();
    let clip = TweenClip::delay(1.).unwrap();
    let first = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
    acacia_tween::engine::handle_on_terminated(&first, &mut world, |_, _| {}).unwrap();
    acacia_tween::engine::handle_complete(&first, &mut world).unwrap();
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).released, 1);
    let (_, allocations) = allocations_during(|| {
        let second = acacia_tween::engine::clip_play(&clip, &mut world).unwrap();
        acacia_tween::engine::handle_on_terminated(&second, &mut world, |_, _| {}).unwrap();
        acacia_tween::engine::handle_complete(&second, &mut world).unwrap();
    });
    assert_eq!(allocations, 0);
    assert_eq!(TweenPlugin::drain_callbacks(&mut world).released, 1);
}

#[test]
fn capacities_the_allocator_refuses_fail_initialization_and_leave_no_runtime() {
    use acacia_benchmark_support::refusing_allocations_over;
    use acacia_tween::{TweenCapacity, TweenError};
    let small = TweenCapacity {
        tweens: 1,
        sequences: 1,
        timeline_nodes: 1,
        callbacks: 1,
        pending_notifications: 1,
    };
    for refused in [
        TweenCapacity {
            tweens: u32::MAX,
            sequences: 0,
            ..small
        },
        TweenCapacity {
            callbacks: u32::MAX,
            ..small
        },
        TweenCapacity {
            pending_notifications: u32::MAX,
            ..small
        },
        TweenCapacity::from(u32::MAX / 2),
    ] {
        let mut world = World::new();
        let result = refusing_allocations_over(1 << 30, || TweenPlugin::initialize(&mut world, refused));
        assert_eq!(result, Err(TweenError::Allocation), "{refused:?}");
        assert!(world.get_resource::<acacia_tween::Tween>().is_none(), "{refused:?}");
        TweenPlugin::initialize(&mut world, small).unwrap();
        assert_eq!(
            acacia_tween::engine::tween_capacity(&world.resource::<acacia_tween::Tween>()),
            2
        );
    }
}
