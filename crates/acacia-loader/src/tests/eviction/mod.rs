
use super::*;

#[test]
fn pool_insert_and_remove() {
    let mut pool = LruPool::new();
    let id = AssetId::new();
    pool.insert(id, 100, PriorityTier::Normal);
    assert!(pool.contains(id));
    assert_eq!(pool.total_bytes(), 100);
    assert_eq!(pool.len(), 1);

    assert!(pool.remove(id));
    assert!(!pool.contains(id));
    assert_eq!(pool.total_bytes(), 0);
    assert_eq!(pool.len(), 0);
}

#[test]
fn pool_insert_duplicate_is_noop() {
    let mut pool = LruPool::new();
    let id = AssetId::new();
    pool.insert(id, 100, PriorityTier::Normal);
    pool.insert(id, 100, PriorityTier::Normal);
    assert_eq!(pool.len(), 1);
    assert_eq!(pool.total_bytes(), 100);
}

#[test]
fn pool_remove_nonexistent_returns_false() {
    let mut pool = LruPool::new();
    assert!(!pool.remove(AssetId::new()));
}

#[test]
fn eviction_respects_priority_order() {
    let mut pool = LruPool::new();
    let low = AssetId::new();
    let normal = AssetId::new();
    let high = AssetId::new();

    pool.insert(high, 100, PriorityTier::High);
    pool.insert(normal, 100, PriorityTier::Normal);
    pool.insert(low, 100, PriorityTier::Low);

    // Budget = 200 -> need to evict 100 bytes. Low goes first.
    let evicted = pool.evict_to_budget(200);
    assert_eq!(evicted.len(), 1);
    assert_eq!(evicted[0], low);
    assert!(!pool.contains(low));
    assert!(pool.contains(normal));
    assert!(pool.contains(high));
}

#[test]
fn eviction_cascade_low_then_normal() {
    let mut pool = LruPool::new();
    let low = AssetId::new();
    let normal = AssetId::new();
    let high = AssetId::new();

    pool.insert(low, 100, PriorityTier::Low);
    pool.insert(normal, 100, PriorityTier::Normal);
    pool.insert(high, 100, PriorityTier::High);

    // Budget = 100 -> need to evict 200. Low + Normal go.
    let evicted = pool.evict_to_budget(100);
    assert_eq!(evicted.len(), 2);
    assert!(evicted.contains(&low));
    assert!(evicted.contains(&normal));
    assert!(pool.contains(high));
    assert_eq!(pool.total_bytes(), 100);
}

#[test]
fn critical_never_evicted() {
    let mut pool = LruPool::new();
    let critical = AssetId::new();
    let normal = AssetId::new();

    pool.insert(critical, 200, PriorityTier::Critical);
    pool.insert(normal, 100, PriorityTier::Normal);

    // Budget = 0 -> evict everything possible.
    let evicted = pool.evict_to_budget(0);
    assert_eq!(evicted.len(), 1);
    assert_eq!(evicted[0], normal);
    assert!(pool.contains(critical));
    assert_eq!(pool.total_bytes(), 200);
}

#[test]
fn eviction_lru_within_same_priority() {
    let mut pool = LruPool::new();
    let older = AssetId::new();
    let newer = AssetId::new();

    pool.insert(older, 100, PriorityTier::Normal);
    pool.insert(newer, 100, PriorityTier::Normal);

    // Budget = 100 -> evict one. Older goes first.
    let evicted = pool.evict_to_budget(100);
    assert_eq!(evicted.len(), 1);
    assert_eq!(evicted[0], older);
    assert!(pool.contains(newer));
}

#[test]
fn eviction_under_budget_is_noop() {
    let mut pool = LruPool::new();
    pool.insert(AssetId::new(), 50, PriorityTier::Normal);
    let evicted = pool.evict_to_budget(100);
    assert!(evicted.is_empty());
    assert_eq!(pool.len(), 1);
}

#[test]
fn re_reference_prevents_eviction() {
    let mut pool = LruPool::new();
    let id1 = AssetId::new();
    let id2 = AssetId::new();

    pool.insert(id1, 100, PriorityTier::Normal);
    pool.insert(id2, 100, PriorityTier::Normal);

    // Re-reference id1 before eviction.
    pool.remove(id1);
    assert_eq!(pool.total_bytes(), 100);

    // Budget = 50 -> evict. Only id2 is in pool.
    let evicted = pool.evict_to_budget(50);
    assert_eq!(evicted.len(), 1);
    assert_eq!(evicted[0], id2);
}

#[test]
fn memory_config_default() {
    let cfg = AssetMemoryConfig::default();
    assert_eq!(cfg.budget_mb, 0);
    assert_eq!(cfg.unreferenced_pool_mb, 256);
}
