//! Generational tween pool tests (see spec 7f §10.1 item 3).

use std::collections::HashSet;

use acacia_core::Entity;
use acacia_tween::ease::EaseKind;
use acacia_tween::pool::{LoopMode, TweenData, TweenId, TweenPool, TweenState, TweenValue};
use acacia_tween::property::TweenProperty;

/// Deterministic [`TweenData`] used across the pool tests.
fn make_data() -> TweenData {
    TweenData {
        entity: Entity::new(1, 1),
        property: TweenProperty::UniformScale,
        value_from: TweenValue::F32(0.0),
        value_to: TweenValue::F32(1.0),
        elapsed: 0.0,
        duration: 1.0,
        ease_fn: EaseKind::Linear.func(),
        ease_kind: EaseKind::Linear,
        loop_mode: LoopMode::Once,
        loop_count: 0,
        delay: 0.0,
        completion: u32::MAX,
        state: TweenState::Active,
    }
}

#[test]
fn invalid_rust_settings_do_not_claim_a_slot() {
    let mut pool = TweenPool::new(1);
    let mut data = make_data();
    data.duration = 0.0;
    data.loop_mode = LoopMode::Loop(0);
    assert_eq!(pool.alloc(data), TweenId::INVALID);
    data.loop_mode = LoopMode::Once;
    data.value_to = TweenValue::F32(f32::NAN);
    assert_eq!(pool.alloc(data), TweenId::INVALID);
    assert_eq!(pool.live_count(), 0);
}

#[test]
fn alloc_then_free_reuses_slot_with_bumped_generation() {
    let mut pool = TweenPool::new(4);
    let first = pool.alloc(make_data());
    assert!(first.is_valid());
    assert!(pool.free(first));

    let second = pool.alloc(make_data());
    assert_eq!(second.index, first.index, "slot index should be reused");
    assert!(
        second.generation > first.generation,
        "generation must strictly increase on reuse (was {}, now {})",
        first.generation,
        second.generation
    );
}

#[test]
fn pool_full_returns_invalid() {
    let capacity = 3u32;
    let mut pool = TweenPool::new(capacity);
    for _ in 0..capacity {
        let id = pool.alloc(make_data());
        assert!(id.is_valid());
    }
    let overflow = pool.alloc(make_data());
    assert_eq!(overflow, TweenId::INVALID);
    assert_eq!(pool.live_count(), capacity);
    assert_eq!(pool.capacity(), capacity);
}

#[test]
fn stale_handle_get_returns_none() {
    let mut pool = TweenPool::new(2);
    let id = pool.alloc(make_data());
    let stale = id;
    assert!(pool.free(id));

    assert!(pool.get(stale).is_none());
    assert!(pool.get_mut(stale).is_none());
}

#[test]
fn stale_handle_free_returns_false() {
    let mut pool = TweenPool::new(2);
    let id = pool.alloc(make_data());
    assert!(pool.free(id));
    assert!(
        !pool.free(id),
        "second free of the same id must return false"
    );
}

#[test]
fn live_count_round_trip() {
    let mut pool = TweenPool::new(8);
    let a = pool.alloc(make_data());
    let b = pool.alloc(make_data());
    let c = pool.alloc(make_data());
    let d = pool.alloc(make_data());
    assert_eq!(pool.live_count(), 4);

    assert!(pool.free(b));
    assert!(pool.free(d));
    assert_eq!(pool.live_count(), 2);

    let _ = pool.alloc(make_data());
    assert_eq!(pool.live_count(), 3);
    assert_eq!(pool.capacity(), 8);

    // Live ids retained should still resolve.
    assert!(pool.get(a).is_some());
    assert!(pool.get(c).is_some());

    // Exactly one slot remains on the free list after the alloc/free/alloc cycle:
    // started with 8 free, allocated 4 (4 free), freed 2 (6 free), alloc 1 (5 free).
    // capacity - live = free slots; one of them just came back from the free list.
    assert_eq!(pool.capacity() - pool.live_count(), 5);
}

#[test]
fn iter_live_mut_visits_only_live() {
    let mut pool = TweenPool::new(4);
    let a = pool.alloc(make_data());
    let b = pool.alloc(make_data());
    let c = pool.alloc(make_data());
    assert!(pool.free(b));

    let live: HashSet<u32> = pool.iter_live_mut().map(|(id, _)| id.index).collect();
    assert_eq!(live.len(), 2);
    assert!(live.contains(&a.index));
    assert!(live.contains(&c.index));
    assert!(!live.contains(&b.index));
}

#[test]
fn phase_gate_slot_reuse_no_growth() {
    // Spec 7f §10.1 item 3: live_count before/after the alloc/free/alloc cycle
    // must match, and capacity is never reallocated.
    let mut pool = TweenPool::new(4);
    let initial_live = pool.live_count();
    let initial_capacity = pool.capacity();

    let id = pool.alloc(make_data());
    let after_alloc = pool.live_count();
    assert_eq!(after_alloc, initial_live + 1);

    assert!(pool.free(id));
    let after_free = pool.live_count();
    assert_eq!(after_free, initial_live);

    let _ = pool.alloc(make_data());
    let after_realloc = pool.live_count();
    assert_eq!(after_realloc, initial_live + 1);

    assert_eq!(pool.capacity(), initial_capacity);
}
