#[cfg(feature = "ffi")]
use acacia_scripting_core::abi::Out;
#[path = "support/outcomes.rs"]
mod outcomes;
use acacia_benchmark_support::{ThreadCountingAllocator, allocations_during};
use acacia_ecs::world::World;
use acacia_tween::{TweenClock, TweenPlugin, TweenUpdatePhase, runtime};
#[cfg(feature = "dimension-3d")]
use outcomes::reported_outcome;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[cfg(feature = "dimension-3d")]
#[test]
fn indexed_replacement_burst_deduplicates_writers_without_allocations() {
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_tween::{TweenClip, TweenConflictPolicy, TweenOutcome, TweenSettings, TweenTarget};
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(&mut world, 1024).unwrap();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    let clip = TweenClip::to(
        TweenTarget::local_rotation_3d(entity).unwrap(),
        glam::Quat::from_rotation_x(1.),
        1.,
        TweenSettings {
            conflict: TweenConflictPolicy::Coexist,
            ..Default::default()
        },
    )
    .unwrap();
    let handles: Vec<_> = (0..512).map(|_| clip.play(&mut world).unwrap()).collect();
    runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
    let incoming = clip
        .with(Default::default())
        .unwrap()
        .play(&mut world)
        .unwrap();
    let (_, allocations) = allocations_during(|| {
        runtime::advance(&mut world, 0., TweenClock::Scaled, TweenUpdatePhase::Update).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
    });
    assert_eq!(allocations, 0);
    assert!(incoming.is_active(&world));
    for handle in handles {
        assert_eq!(
            reported_outcome(&mut world, &handle),
            TweenOutcome::Replaced
        );
    }
}

#[cfg(feature = "dimension-3d")]
#[test]
fn a_one_shot_sequence_starts_on_the_storage_of_the_last_one() {
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_tween::{Tween, TweenHandle, TweenTarget};
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    TweenPlugin::initialize(&mut world, 16).unwrap();
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    let start = |world: &mut World| -> TweenHandle {
        Tween::sequence(world)
            .unwrap()
            .join(
                TweenTarget::local_position_3d(entity).unwrap(),
                glam::Vec3::X,
                1.,
                Default::default(),
            )
            .unwrap()
            .join(
                TweenTarget::local_scale_3d(entity).unwrap(),
                glam::Vec3::ONE,
                1.,
                Default::default(),
            )
            .unwrap()
            .play()
            .unwrap()
    };
    start(&mut world).kill(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    let (handle, allocations) = allocations_during(|| start(&mut world));
    assert_eq!(allocations, 0);
    assert!(handle.is_active(&world));
}

#[cfg(all(feature = "camera-2d", feature = "camera-3d"))]
#[test]
fn camera_adapter_sampling_and_completion_allocate_nothing() {
    use acacia_render2d::{Camera2D, PixelsPerUnit, ScreenSize};
    use acacia_render3d::Camera3D;
    use acacia_tween::{TweenClip, TweenTarget};
    let mut world = World::new();
    world.register_component::<Camera2D>("Camera2D");
    world.register_component::<Camera3D>("Camera3D");
    world.insert_resource(ScreenSize {
        width: 800,
        height: 600,
    });
    world.insert_resource(PixelsPerUnit(100.));
    let two = world.spawn();
    let three = world.spawn();
    world.add_component(two, Camera2D::default());
    world.add_component(three, Camera3D::default());
    let handle = TweenClip::to(
        TweenTarget::camera_orthographic_size(two).unwrap(),
        10.,
        1.,
        Default::default(),
    )
    .unwrap()
    .join(
        TweenClip::to(
            TweenTarget::camera_field_of_view(three).unwrap(),
            1.,
            1.,
            Default::default(),
        )
        .unwrap(),
    )
    .unwrap()
    .play(&mut world)
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..128 {
            runtime::advance(
                &mut world,
                1. / 128.,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
        }
    });
    assert!(!handle.is_active(&world));
    assert_eq!(allocations, 0);
}

#[cfg(feature = "audio")]
#[test]
fn audio_target_updates_and_completion_allocate_nothing() {
    use acacia_audio::{AudioClip, AudioConfig, AudioState, PlayOptions};
    use acacia_tween::{TweenClip, TweenTarget};
    let mut world = World::new();
    let (sender, receiver) = crossbeam_channel::bounded(4096);
    let mut audio = AudioState::new(sender, &AudioConfig::default());
    let clip = AudioClip::buffered(vec![0.; 64].into(), 48_000, 1, 64, 64. / 48_000.);
    let voice = audio.play(&clip, &PlayOptions::default()).unwrap();
    world.insert_resource(audio);
    let handle = TweenClip::to(TweenTarget::audio_volume(voice), 0., 1., Default::default())
        .unwrap()
        .play(&mut world)
        .unwrap();
    receiver.try_iter().for_each(drop);
    let (_, allocations) = allocations_during(|| {
        for _ in 0..128 {
            runtime::advance(
                &mut world,
                1. / 128.,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            assert!(TweenPlugin::drain_callbacks(&mut world).failures.is_empty());
            receiver.try_iter().for_each(drop);
        }
    });
    assert!(!handle.is_active(&world));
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
        .append(TweenClip::callback(|_| {}))
        .unwrap()
        .with(TweenSettings {
            clock: TweenClock::Manual,
            repeat: TweenRepeat::restart(256).unwrap(),
            ..Default::default()
        })
        .unwrap();
    clip.play(&mut world).unwrap();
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
    let handle = clip.play(&mut world).unwrap();
    let (_, allocations) = allocations_during(|| {
        assert_eq!(
            TweenPlugin::advance_manual(&mut world, 1e9),
            Err(TweenError::CapacityExceeded)
        );
        assert_eq!(
            handle.complete(&mut world),
            Err(TweenError::CapacityExceeded)
        );
        handle.kill(&mut world).unwrap();
        assert_eq!(TweenPlugin::drain_callbacks(&mut world).released, 1);
    });
    assert_eq!(allocations, 0);
}

#[cfg(feature = "dimension-3d")]
#[test]
fn eased_sequence_capture_and_callback_mapping_allocate_nothing_during_ticks() {
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_tween::{TweenClip, TweenSettings, TweenTarget, ease::EaseKind};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    let mut world = World::new();
    world.register_component::<LocalTransform3D>("Transform");
    let entity = world.spawn();
    world.add_component(entity, LocalTransform3D::default());
    let calls = Arc::new(AtomicUsize::new(0));
    let mut clip = TweenClip::sequence()
        .append(
            TweenClip::to(
                TweenTarget::local_position_3d(entity).unwrap(),
                glam::Vec3::X * 10.,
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
                TweenClip::callback(move |_| {
                    calls.fetch_add(1, Ordering::Relaxed);
                }),
            )
            .unwrap();
    }
    clip.with(TweenSettings {
        ease: EaseKind::InQuad.into(),
        ..Default::default()
    })
    .unwrap()
    .play(&mut world)
    .unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..16 {
            runtime::advance(
                &mut world,
                0.0625,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
            assert!(runtime::dispatch(&mut world).is_empty());
        }
    });
    assert_eq!(allocations, 0);
    assert_eq!(calls.load(Ordering::Relaxed), 5);
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(entity)
            .unwrap()
            .position
            .x,
        10.
    );
}

#[cfg(feature = "dimension-3d")]
#[test]
fn nested_incremental_group_sampling_uses_provisioned_write_storage() {
    use acacia_ecs::{hierarchy::Parent, transform3d::LocalTransform3D};
    use acacia_tween::{TweenClip, TweenRepeat, TweenSettings, TweenTarget};
    let mut world = World::new();
    world.register_component::<Parent>("Parent");
    world.register_component::<LocalTransform3D>("Transform");
    let parent = world.spawn();
    world.add_component(parent, LocalTransform3D::default());
    let child = world.spawn();
    world.add_component(child, Parent(parent));
    world.add_component(child, LocalTransform3D::default());
    let mut clip = TweenClip::to(
        TweenTarget::world_position_3d(child).unwrap(),
        glam::Vec3::X * 2.,
        1.,
        Default::default(),
    )
    .unwrap()
    .join(
        TweenClip::to(
            TweenTarget::local_position_3d(parent).unwrap(),
            glam::Vec3::X,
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
    let handle = clip.play(&mut world).unwrap();
    let (_, allocations) = allocations_during(|| {
        for _ in 0..32 {
            runtime::advance(
                &mut world,
                0.25,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
        }
        runtime::dispatch(&mut world);
    });
    assert_eq!(allocations, 0);
    assert!(!handle.is_active(&world));
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(parent)
            .unwrap()
            .position
            .x,
        8.
    );
    assert_eq!(
        world
            .get_component::<LocalTransform3D>(child)
            .unwrap()
            .position
            .x,
        8.
    );
}

#[cfg(all(feature = "ffi", feature = "dimension-3d"))]
#[path = "allocations/ffi.rs"]
mod ffi_allocations;

#[cfg(feature = "dimension-3d")]
#[test]
fn first_mass_completion_and_kill_with_callbacks_use_provisioned_storage() {
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_tween::{TweenClip, TweenConflictPolicy, TweenSettings, TweenTarget};
    use std::sync::{
        Arc,
        atomic::{AtomicUsize, Ordering},
    };
    for kill in [false, true] {
        let mut world = World::new();
        world.register_component::<LocalTransform3D>("Transform");
        TweenPlugin::initialize(&mut world, 1024).unwrap();
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::default());
        let markers = Arc::new(AtomicUsize::new(0));
        let terminations = Arc::new(AtomicUsize::new(0));
        let marker = markers.clone();
        let clip = TweenClip::to(
            TweenTarget::local_position_3d(entity).unwrap(),
            glam::Vec3::ONE,
            1.,
            TweenSettings::default(),
        )
        .unwrap()
        .append(TweenClip::callback(move |_| {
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
                clip.play(&mut world)
                    .unwrap()
                    .on_terminated(&mut world, move |_, _| {
                        ended.fetch_add(1, Ordering::Relaxed);
                    })
                    .unwrap();
            }
            let (_, allocations) = allocations_during(|| {
                if kill {
                    runtime::kill_all(&mut world, entity);
                } else {
                    runtime::advance(&mut world, 1., TweenClock::Scaled, TweenUpdatePhase::Update)
                        .unwrap();
                }
                assert!(runtime::dispatch(&mut world).is_empty());
            });
            assert_eq!(allocations, 0, "kill={kill}, wave={wave}");
            assert_eq!(terminations.load(Ordering::Relaxed), 1024 * wave);
            assert_eq!(
                markers.load(Ordering::Relaxed),
                if kill { 0 } else { 1024 * wave }
            );
            assert_eq!(runtime::active_count(&world), 0);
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
            runtime::advance(
                &mut world,
                0.016,
                TweenClock::Scaled,
                TweenUpdatePhase::Update,
            )
            .unwrap();
        }
    });
    assert_eq!(allocations, 0, "empty updates must not re-box resources");
}

#[cfg(feature = "dimension-3d")]
#[test]
fn native_timeline_steady_updates_allocate_nothing_at_sparse_and_dense_occupancy() {
    use acacia_ecs::transform3d::LocalTransform3D;
    use acacia_tween::{
        TweenClip, TweenClock, TweenSettings, TweenTarget, TweenUpdatePhase,
        runtime::{self, TweenRuntime},
    };
    use glam::Vec3;
    for capacity in [64, 65_536] {
        for live in [0, 1, 32, 33] {
            let mut world = World::new();
            world.register_component::<LocalTransform3D>("LocalTransform3D");
            world.insert_resource(TweenRuntime::new(capacity));
            for _ in 0..live {
                let entity = world.spawn();
                world.add_component(entity, LocalTransform3D::identity());
                TweenClip::to(
                    TweenTarget::local_position_3d(entity).unwrap(),
                    Vec3::ONE,
                    1000.0,
                    TweenSettings::default(),
                )
                .unwrap()
                .play(&mut world)
                .unwrap();
            }
            // Includes first activation/start capture, rather than warming it away.
            let (_, allocations) = allocations_during(|| {
                for _ in 0..100 {
                    runtime::advance(
                        &mut world,
                        0.016,
                        TweenClock::Scaled,
                        TweenUpdatePhase::Update,
                    )
                    .unwrap();
                    assert!(runtime::dispatch(&mut world).is_empty());
                }
            });
            assert_eq!(allocations, 0, "capacity={capacity}, live={live}");
        }
    }
}

#[cfg(feature = "ffi")]
#[test]
fn bridge_batch_draining_preserves_fifo_without_allocating_or_moving_the_tail() {
    use acacia_scripting_core::{StatusCode, ffi::world_ptr::enter_world};
    use acacia_tween::{
        CompletionQueueFfi, TweenCompletedFfiEntry,
        ffi::{TweenCompletedFfi, acacia_tween_drain_completions},
    };
    let mut world = World::new();
    let mut queue = CompletionQueueFfi::default();
    for callback_id in 0..1024 {
        queue.pending.push_back(TweenCompletedFfiEntry {
            tween_id_index: 0,
            tween_id_generation: 0,
            entity_bits: 0,
            callback_id,
            invoke: 1,
            value_kind: 0,
            value: [0.; 4],
        });
    }
    let tail_address = &queue.pending[1023] as *const _;
    world.insert_resource(queue);
    enter_world(&mut world, |scope| {
        let mut queued = 0;
        // Initialize bridge world-borrow bookkeeping without consuming queue entries.
        assert_eq!(
            // SAFETY: zero capacity permits a null buffer; queued is writable/aligned.
            unsafe {
                acacia_tween_drain_completions(std::ptr::null_mut(), 0, Out::from(&mut queued))
            },
            StatusCode::Ok
        );
        assert_eq!(queued, 1024);
        let mut records = [TweenCompletedFfi {
            tween_id_index: 0,
            tween_id_generation: 0,
            entity: 0,
            callback_id: 0,
            invoke: 0,
            value_kind: 0,
            value_x: 0.,
            value_y: 0.,
            value_z: 0.,
            value_w: 0.,
        }; 64];
        let (_, allocations) = allocations_during(|| {
            for batch in 0..16 {
                let mut count = 0;
                assert_eq!(
                    // SAFETY: array and count provide the advertised writable, aligned storage.
                    unsafe {
                        acacia_tween_drain_completions(
                            records.as_mut_ptr(),
                            64,
                            Out::from(&mut count),
                        )
                    },
                    StatusCode::Ok
                );
                assert_eq!(count, 64);
                for (index, record) in records.iter().enumerate() {
                    assert_eq!(record.callback_id, batch * 64 + index as u64);
                }
                if batch < 15 {
                    assert_eq!(
                        scope.with_mut(|world| world
                            .resource::<CompletionQueueFfi>()
                            .pending
                            .back()
                            .unwrap() as *const _),
                        tail_address
                    );
                }
            }
        });
        assert_eq!(allocations, 0);
        assert!(scope.with_mut(|world| world.resource::<CompletionQueueFfi>().pending.is_empty()));
    })
    .unwrap();
}

#[test]
fn snapshots_copy_into_caller_storage_without_allocating() {
    use acacia_tween::{TweenClip, TweenSnapshot};
    let mut world = World::new();
    for _ in 0..130 {
        TweenClip::delay(1.).unwrap().play(&mut world).unwrap();
    }
    let mut output = [TweenSnapshot::default(); 130];
    let (written, allocations) =
        allocations_during(|| TweenPlugin::copy_snapshots(&world, &mut output));
    assert_eq!(written, 130);
    assert_eq!(allocations, 0);
}

#[test]
fn successful_dispatch_reports_need_no_report_allocations() {
    use acacia_tween::TweenClip;
    let mut world = World::new();
    for _ in 0..64 {
        let handle = TweenClip::callback(|_| {}).play(&mut world).unwrap();
        handle.on_complete(&mut world, |_| {}).unwrap();
        handle.on_terminated(&mut world, |_, _| {}).unwrap();
        handle.complete(&mut world).unwrap();
    }
    let (report, allocations) = allocations_during(|| TweenPlugin::drain_callbacks(&mut world));
    assert_eq!((report.invoked, report.released), (192, 192));
    assert!(report.failures.is_empty());
    assert_eq!(allocations, 0);
}
