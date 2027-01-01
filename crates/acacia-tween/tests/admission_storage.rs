#![cfg(feature = "dimension-3d")]

use acacia_benchmark_support::{ThreadCountingAllocator, counting_alloc::measure_memory_operations};
use acacia_ecs::{World, transform3d::Transform3D};
use acacia_tween::{TweenBindings, TweenCapacity, TweenClip, TweenError, TweenPlugin, TweenTarget};
use std::sync::Arc;

#[global_allocator]
static ALLOCATOR: ThreadCountingAllocator = ThreadCountingAllocator;

#[test]
fn failed_admission_preserves_warm_allocations_and_releases_partial_bindings() {
    for failure in ["missing", "invalid", "capacity"] {
        let mut world = World::new();
        TweenPlugin::initialize(
            &mut world,
            TweenCapacity {
                tweens: 4,
                sequences: 4,
                timeline_nodes: 256,
                callbacks: 1,
                pending_notifications: 32,
            },
        )
        .unwrap();
        world.register_component::<Transform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, Transform3D::identity());
        let invalid = world.spawn();
        world.despawn(invalid);
        let target = TweenTarget::local_position_3d(entity).unwrap();
        let blocker = acacia_tween::engine::clip_play(&TweenClip::delay(10.).unwrap(), &mut world).unwrap();
        let mut clip = TweenClip::sequence()
            .append(TweenClip::callback("marker").unwrap())
            .unwrap();
        for i in 0..16 {
            clip = clip
                .append(
                    TweenClip::to(
                        TweenTarget::named(if i == 15 { "last" } else { "target" }).unwrap(),
                        acacia_core::Vector3::UNIT_X,
                        1.,
                        Default::default(),
                    )
                    .unwrap(),
                )
                .unwrap();
        }
        let mut bindings = TweenBindings::new();
        bindings.bind_target("target", target.clone()).unwrap();
        bindings.bind_target("last", target.clone()).unwrap();
        acacia_tween::engine::bindings_bind_callback(&mut bindings, "marker", |_| {}).unwrap();
        let warm = acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap();
        acacia_tween::engine::handle_kill(&warm, &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        let mut warm = None;
        let baseline = measure_memory_operations(|| {
            warm = Some(acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap());
        });
        acacia_tween::engine::handle_kill(&warm.unwrap(), &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        if failure == "capacity" {
            acacia_tween::engine::handle_on_complete(&blocker, &mut world, |_| {}).unwrap();
        }
        let before = TweenPlugin::get_statistics(&world);
        for _ in 0..8 {
            let captured = Arc::new(42);
            let weak = Arc::downgrade(&captured);
            let mut rejected = TweenBindings::new();
            acacia_tween::engine::bindings_bind_callback(&mut rejected, "marker", move |_| {
                std::hint::black_box(&captured);
            })
            .unwrap();
            rejected.bind_target("target", target.clone()).unwrap();
            if failure != "missing" {
                rejected
                    .bind_target(
                        "last",
                        if failure == "invalid" {
                            TweenTarget::local_position_3d(invalid).unwrap()
                        } else {
                            target.clone()
                        },
                    )
                    .unwrap();
            }
            assert_eq!(
                acacia_tween::engine::clip_play_with(&clip, &mut world, &rejected).unwrap_err(),
                if failure == "capacity" {
                    TweenError::CapacityExceeded
                } else {
                    TweenError::MissingBinding
                }
            );
            drop(rejected);
            assert!(weak.upgrade().is_none(), "{failure} retained a partial callback");
            assert_eq!(TweenPlugin::get_statistics(&world), before);
        }
        acacia_tween::engine::handle_kill(&blocker, &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        let mut replay = None;
        let after_failure = measure_memory_operations(|| {
            replay = Some(acacia_tween::engine::clip_play_with(&clip, &mut world, &bindings).unwrap());
        });
        let replay = replay.unwrap();
        assert!(
            after_failure.allocations <= baseline.allocations,
            "{failure}: {after_failure:?}, baseline: {baseline:?}"
        );
        assert!(
            after_failure.allocated_bytes <= baseline.allocated_bytes,
            "{failure}: {after_failure:?}, baseline: {baseline:?}"
        );
        acacia_tween::engine::handle_complete(&replay, &mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(
            world.get_component::<Transform3D>(entity).unwrap().local_position(),
            acacia_core::Vector3::UNIT_X
        );
    }
}
