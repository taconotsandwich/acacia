use super::*;

#[test]
fn byte_budget_counts_all_vectors_and_rejects_oversized_histories() {
    let mut pool = StoragePool::new(4, 16);
    let storage = Storage {
        nodes: Vec::with_capacity(2),
        completion_backup: Vec::with_capacity(4),
        activation_order: Vec::with_capacity(4),
        times: Vec::with_capacity(4),
        capture_order: Vec::with_capacity(8),
        ordered_writes: Vec::with_capacity(4),
    };
    let bytes = storage.retained_bytes();
    assert!(bytes > storage.nodes.capacity() * size_of::<Node>());
    pool.restore(storage);
    assert_eq!(pool.retained_bytes, bytes);
    let mut storage = pool.take(2);
    assert_eq!(pool.retained_bytes, 0);
    storage.ordered_writes.reserve(pool.byte_limit);
    pool.restore(storage);
    assert_eq!(pool.retained_bytes, 0);
    assert!(pool.spare.is_empty());
}

#[test]
fn reset_trims_spare_storage_without_erasing_settled_waits() {
    use crate::{TweenClip, TweenOutcome, TweenPlugin, handle::tests::settled, runtime::TweenRuntime};
    let mut world = acacia_ecs::World::new();
    let clip = TweenClip::delay(1.)
        .unwrap()
        .append(TweenClip::delay(1.).unwrap())
        .unwrap();
    let old = clip.play(&mut world).unwrap();
    let mut old_wait = old.wait_async(&mut world, None).unwrap();
    old.kill(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert!(world.get_resource::<TweenRuntime>().unwrap().storage.retained_bytes > 0);
    let active = clip.play(&mut world).unwrap();
    let mut active_wait = active.wait_async(&mut world, None).unwrap();
    TweenPlugin::reset(&mut world);
    assert_eq!(world.get_resource::<TweenRuntime>().unwrap().storage.retained_bytes, 0);
    assert_eq!(settled(&mut old_wait).outcome, TweenOutcome::Killed);
    assert_eq!(settled(&mut active_wait).outcome, TweenOutcome::SessionReset);
    clip.play(&mut world).unwrap().complete(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert!(world.get_resource::<TweenRuntime>().unwrap().storage.retained_bytes > 0);
}

#[test]
fn recycled_storage_releases_captures_while_old_waits_stay_settled() {
    use crate::{TweenClip, TweenOutcome, TweenPlugin, handle::tests::settled};
    use std::sync::Arc;
    let mut world = acacia_ecs::World::new();
    let captured = Arc::new(42);
    let weak = Arc::downgrade(&captured);
    let clip = TweenClip::delay(1.)
        .unwrap()
        .append(TweenClip::native_callback(move |_| {
            std::hint::black_box(&captured);
        }))
        .unwrap();
    let old = clip.play(&mut world).unwrap();
    let mut wait = old.wait_async(&mut world, None).unwrap();
    drop(clip);
    old.kill(&mut world).unwrap();
    TweenPlugin::drain_callbacks(&mut world);
    assert!(weak.upgrade().is_none());
    for _ in 0..32 {
        let next = TweenClip::delay(2.).unwrap().play(&mut world).unwrap();
        assert_ne!(old.id(), next.id());
        assert_eq!(settled(&mut wait).outcome, TweenOutcome::Killed);
        next.kill(&mut world).unwrap();
        TweenPlugin::drain_callbacks(&mut world);
    }
    drop(world);
    assert_eq!(settled(&mut wait).outcome, TweenOutcome::Killed);
}

#[test]
fn take_nodes_reduces_retained_bytes_by_node_capacity_bytes() {
    let mut pool = StoragePool::new(4, 16);
    let storage = Storage {
        nodes: Vec::with_capacity(4),
        times: Vec::with_capacity(2),
        ..Default::default()
    };
    let expected_times_bytes = storage.times.capacity() * size_of::<Option<NodeTime>>();
    pool.restore(storage);
    let nodes = pool.take_nodes();
    assert_eq!(nodes.capacity(), 4);
    assert_eq!(pool.retained_bytes, expected_times_bytes);
    let _ = pool.take_group();
    assert_eq!(pool.retained_bytes, 0);
}
