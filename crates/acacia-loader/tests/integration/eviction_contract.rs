use acacia_core::AssetId;
use acacia_loader::{LruPool, PriorityTier};
use uuid::Uuid;

#[path = "../../benches/support/eviction_workload.rs"]
mod workload;
use workload::{POOL_SIZES, TIERS, Workload};

fn id(value: u128) -> AssetId {
    AssetId::from_uuid(Uuid::from_u128(value))
}

#[test]
fn duplicate_inputs_preserve_size_tier_and_fifo_for_every_tier_pair() {
    for original in TIERS {
        for attempted in TIERS {
            let mut pool = LruPool::new();
            pool.insert(id(1), 10, original);
            pool.insert(id(2), 20, original);
            pool.insert(id(1), u64::from(u32::MAX), attempted);
            pool.insert(id(1), 0, attempted);
            pool.insert(id(3), 30, original);
            assert_eq!(pool.len(), 3);
            assert_eq!(pool.total_bytes(), 60);

            if original == PriorityTier::Critical {
                assert!(pool.evict_to_budget(0).is_empty());
                assert_eq!(pool.total_bytes(), 60);
                assert!(pool.remove(id(1)));
                assert_eq!(pool.total_bytes(), 50);
            } else {
                assert_eq!(pool.evict_to_budget(0), vec![id(1), id(2), id(3)]);
                assert!(pool.is_empty());
                assert_eq!(pool.total_bytes(), 0);
            }
        }
    }
}

#[test]
fn membership_queries_do_not_refresh_fifo() {
    let mut pool = LruPool::new();
    for value in 1..=3 {
        pool.insert(id(value), 10, PriorityTier::Normal);
    }
    assert!(pool.contains(id(2)));
    assert!(pool.contains(id(1)));
    assert!(!pool.contains(id(4)));
    assert_eq!(pool.evict_to_budget(0), vec![id(1), id(2), id(3)]);
}

#[test]
fn removing_any_position_preserves_surviving_fifo() {
    for tier in TIERS[..3].iter().copied() {
        for removed in 1..=5 {
            let mut pool = LruPool::new();
            for value in 1..=5 {
                pool.insert(id(value), 10, tier);
            }
            assert!(pool.remove(id(removed)));
            assert!(!pool.remove(id(removed)));
            assert_eq!(pool.total_bytes(), 40);
            pool.insert(id(6), 10, tier);
            let expected: Vec<_> = (1..=6).filter(|&value| value != removed).map(id).collect();
            assert_eq!(pool.evict_to_budget(0), expected);
            assert!(pool.is_empty());
        }
    }
}

#[test]
fn reinsertion_uses_new_size_priority_and_fifo_position_for_every_tier_pair() {
    for original in TIERS {
        for destination in TIERS {
            let mut pool = LruPool::new();
            pool.insert(id(1), 10, original);
            pool.insert(id(2), 20, destination);
            pool.insert(id(3), 30, destination);
            assert!(pool.remove(id(1)));
            assert_eq!(pool.total_bytes(), 50);
            pool.insert(id(1), 40, destination);
            pool.insert(id(4), 50, destination);
            assert_eq!(pool.total_bytes(), 140);
            assert_eq!(pool.len(), 4);
            if destination == PriorityTier::Critical {
                assert!(pool.evict_to_budget(0).is_empty());
                assert!(pool.remove(id(1)));
                assert_eq!(pool.total_bytes(), 100);
            } else {
                assert_eq!(pool.evict_to_budget(0), vec![id(2), id(3), id(1), id(4)]);
                assert!(pool.is_empty());
                assert_eq!(pool.total_bytes(), 0);
            }
        }
    }
}

#[test]
fn interleaved_tiers_keep_fifo_across_partial_eviction_calls() {
    let mut pool = LruPool::new();
    for (value, tier) in [
        (1, PriorityTier::High),
        (2, PriorityTier::Critical),
        (3, PriorityTier::Normal),
        (4, PriorityTier::Low),
        (5, PriorityTier::Normal),
        (6, PriorityTier::Critical),
        (7, PriorityTier::Low),
        (8, PriorityTier::High),
    ] {
        pool.insert(id(value), 10, tier);
    }
    assert_eq!(pool.evict_to_budget(65), vec![id(4), id(7)]);
    assert_eq!(pool.total_bytes(), 60);
    pool.insert(id(9), 10, PriorityTier::Low);
    assert_eq!(pool.evict_to_budget(50), vec![id(9), id(3)]);
    assert_eq!(pool.evict_to_budget(0), vec![id(5), id(1), id(8)]);
    assert_eq!(pool.len(), 2);
    assert_eq!(pool.total_bytes(), 20);
    assert!(pool.contains(id(2)));
    assert!(pool.contains(id(6)));
    assert!(pool.evict_to_budget(0).is_empty());
}

#[test]
fn accounting_exceeds_u32_and_insertion_never_evicts_automatically() {
    let mut pool = LruPool::new();
    for (index, tier) in TIERS.into_iter().enumerate() {
        pool.insert(id(index as u128), u64::from(u32::MAX), tier);
    }
    let size = u64::from(u32::MAX);
    assert_eq!(pool.len(), 4);
    assert_eq!(pool.total_bytes(), 4 * size);
    assert!(pool.contains(AssetId::NIL));
    assert!(!pool.remove(id(99)));
    assert_eq!(pool.total_bytes(), 4 * size);
    assert_eq!(pool.evict_to_budget(2 * size), vec![id(0), id(1)]);
    assert_eq!(pool.total_bytes(), 2 * size);
    assert!(pool.remove(id(3)));
    assert_eq!(pool.total_bytes(), size);
    assert_eq!(pool.evict_to_budget(0), vec![id(2)]);
    assert_eq!(pool.total_bytes(), 0);
    assert!(pool.is_empty());
}

#[test]
fn zero_sized_entries_obey_fifo_and_eviction_stops_at_budget() {
    let mut pool = LruPool::new();
    pool.insert(id(1), 0, PriorityTier::Low);
    pool.insert(id(2), 10, PriorityTier::Low);
    pool.insert(id(3), 0, PriorityTier::Low);
    pool.insert(id(4), 5, PriorityTier::Critical);
    assert_eq!(pool.evict_to_budget(5), vec![id(1), id(2)]);
    assert_eq!(pool.len(), 2);
    assert_eq!(pool.total_bytes(), 5);
    assert!(pool.evict_to_budget(5).is_empty());
    assert_eq!(pool.evict_to_budget(0), vec![id(3)]);
    assert_eq!(pool.total_bytes(), 5);
    assert!(!pool.is_empty());
}

#[test]
fn zero_byte_pool_retains_members_without_pressure() {
    let mut pool = LruPool::new();
    assert!(pool.evict_to_budget(0).is_empty());
    assert!(pool.is_empty());
    for (index, tier) in TIERS.into_iter().enumerate() {
        pool.insert(id(index as u128), 0, tier);
    }
    assert!(pool.evict_to_budget(0).is_empty());
    assert_eq!(pool.len(), 4);
    assert!(!pool.is_empty());
    for index in 0..4 {
        assert!(pool.remove(id(index)));
        assert_eq!(pool.total_bytes(), 0);
    }
    assert!(pool.is_empty());
}

#[test]
fn evicted_ids_can_be_reinserted_with_new_metadata() {
    let mut pool = LruPool::new();
    pool.insert(id(1), 10, PriorityTier::Low);
    pool.insert(id(2), 20, PriorityTier::High);
    assert_eq!(pool.evict_to_budget(20), vec![id(1)]);
    pool.insert(id(1), 30, PriorityTier::High);
    assert_eq!(pool.total_bytes(), 50);
    assert_eq!(pool.evict_to_budget(0), vec![id(2), id(1)]);
}

#[test]
fn public_benchmark_workloads_preserve_contract_at_every_pool_size() {
    for size in POOL_SIZES {
        Workload::new(size).verify();
    }
}
