#![cfg(feature = "dimension-3d")]

use acacia_benchmark_support::{
    ThreadCountingAllocator, counting_alloc::measure_memory_operations,
};
use acacia_ecs::{World, transform3d::LocalTransform3D};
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
        world.register_component::<LocalTransform3D>("Transform");
        let entity = world.spawn();
        world.add_component(entity, LocalTransform3D::identity());
        let invalid = world.spawn();
        world.despawn(invalid);
        let target = TweenTarget::local_position_3d(entity).unwrap();
        let blocker = TweenClip::delay(10.).unwrap().play(&mut world).unwrap();
        let mut clip = TweenClip::sequence()
            .append(TweenClip::named_callback("marker").unwrap())
            .unwrap();
        for i in 0..16 {
            clip = clip
                .append(
                    TweenClip::to(
                        TweenTarget::named(if i == 15 { "last" } else { "target" }).unwrap(),
                        glam::Vec3::X,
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
        bindings.bind_callback("marker", |_| {}).unwrap();
        let warm = clip.play_with(&mut world, &bindings).unwrap();
        warm.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        let mut warm = None;
        let baseline = measure_memory_operations(|| {
            warm = Some(clip.play_with(&mut world, &bindings).unwrap());
        });
        warm.unwrap().kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        if failure == "capacity" {
            blocker.on_complete(&mut world, |_| {}).unwrap();
        }
        let before = TweenPlugin::get_statistics(&world);
        for _ in 0..8 {
            let captured = Arc::new(42);
            let weak = Arc::downgrade(&captured);
            let mut rejected = TweenBindings::new();
            rejected
                .bind_callback("marker", move |_| {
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
                clip.play_with(&mut world, &rejected).unwrap_err(),
                if failure == "capacity" {
                    TweenError::CapacityExceeded
                } else {
                    TweenError::MissingBinding
                }
            );
            drop(rejected);
            assert!(
                weak.upgrade().is_none(),
                "{failure} retained a partial callback"
            );
            assert_eq!(TweenPlugin::get_statistics(&world), before);
        }
        blocker.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        let mut replay = None;
        let after_failure = measure_memory_operations(|| {
            replay = Some(clip.play_with(&mut world, &bindings).unwrap());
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
        replay.complete(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
        assert_eq!(
            world
                .get_component::<LocalTransform3D>(entity)
                .unwrap()
                .position,
            glam::Vec3::X
        );
    }
}
