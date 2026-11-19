use acacia_core::AssetId;
use acacia_loader::{LruPool, PriorityTier};
use std::hint::black_box;

pub const POOL_SIZES: [usize; 7] = [0, 1, 4, 16, 64, 256, 4096];
pub const TIERS: [PriorityTier; 4] = [
    PriorityTier::Low,
    PriorityTier::Normal,
    PriorityTier::High,
    PriorityTier::Critical,
];

#[derive(Clone, Copy)]
pub struct Asset {
    pub id: AssetId,
    pub size: u32,
    pub tier: PriorityTier,
}

pub struct Workload {
    pub assets: Vec<Asset>,
    pub misses: Vec<AssetId>,
    pub total_bytes: u64,
    pub critical_bytes: u64,
    pub partial_budget: u64,
}

impl Workload {
    pub fn new(size: usize) -> Self {
        // Deterministic UUIDs and all input storage are prepared outside measurement.
        // Interleave tiers so eviction must establish priority order.
        let assets: Vec<_> = (0..size)
            .map(|index| Asset {
                id: AssetId::from_stable_name(&format!("eviction-bench/asset/{index}")),
                size: 64 + (index % 8) as u32 * 128,
                tier: TIERS[(index * 3 + 2) % TIERS.len()],
            })
            .collect();
        let misses = (0..size.max(1))
            .map(|index| AssetId::from_stable_name(&format!("eviction-bench/miss/{index}")))
            .collect();
        let total_bytes = assets.iter().map(|asset| u64::from(asset.size)).sum();
        let critical_bytes = assets
            .iter()
            .filter(|asset| asset.tier == PriorityTier::Critical)
            .map(|asset| u64::from(asset.size))
            .sum();
        Self {
            assets,
            misses,
            total_bytes,
            critical_bytes,
            partial_budget: critical_bytes + (total_bytes - critical_bytes) / 2,
        }
    }

    pub fn populate(&self) -> LruPool {
        let mut pool = LruPool::new();
        for asset in &self.assets {
            pool.insert(
                black_box(asset.id),
                black_box(u64::from(asset.size)),
                black_box(asset.tier),
            );
        }
        pool
    }

    pub fn contains_hits(&self, pool: &LruPool) -> usize {
        self.assets
            .iter()
            .filter(|asset| black_box(pool.contains(black_box(asset.id))))
            .count()
    }

    pub fn contains_misses(&self, pool: &LruPool) -> usize {
        self.misses
            .iter()
            .filter(|id| black_box(pool.contains(black_box(**id))))
            .count()
    }

    pub fn duplicate_hits(&self, pool: &mut LruPool) {
        for asset in &self.assets {
            // Both fields differ, including attempts to promote/demote Critical.
            let tier = TIERS[(asset.tier as usize + 1) % TIERS.len()];
            pool.insert(
                black_box(asset.id),
                black_box(u64::from(asset.size) + 17),
                black_box(tier),
            );
        }
    }

    pub fn re_reference_reinsert(&self, pool: &mut LruPool) {
        for asset in &self.assets {
            black_box(pool.remove(black_box(asset.id)));
            let tier = TIERS[(asset.tier as usize + 1) % TIERS.len()];
            pool.insert(
                black_box(asset.id),
                black_box(u64::from(asset.size) + 17),
                black_box(tier),
            );
            black_box(pool.remove(black_box(asset.id)));
            pool.insert(
                black_box(asset.id),
                black_box(u64::from(asset.size)),
                black_box(asset.tier),
            );
        }
    }

    pub fn expected_evictions(&self, budget: u64) -> Vec<AssetId> {
        let mut remaining = self.total_bytes;
        let mut evicted = Vec::new();
        for tier in [PriorityTier::Low, PriorityTier::Normal, PriorityTier::High] {
            for asset in self.assets.iter().filter(|asset| asset.tier == tier) {
                if remaining <= budget {
                    return evicted;
                }
                remaining -= u64::from(asset.size);
                evicted.push(asset.id);
            }
        }
        evicted
    }

    pub fn verify(&self) {
        let mut pool = self.populate();
        assert_eq!(pool.len(), self.assets.len());
        assert_eq!(pool.total_bytes(), self.total_bytes);
        assert_eq!(self.contains_hits(&pool), self.assets.len());
        assert_eq!(self.contains_misses(&pool), 0);
        self.duplicate_hits(&mut pool);
        assert_eq!(pool.len(), self.assets.len());
        assert_eq!(pool.total_bytes(), self.total_bytes);
        assert_eq!(pool.evict_to_budget(0), self.expected_evictions(0));
        assert_eq!(pool.total_bytes(), self.critical_bytes);

        let mut pool = self.populate();
        for _ in 0..3 {
            self.re_reference_reinsert(&mut pool);
            assert_eq!(pool.len(), self.assets.len());
            assert_eq!(pool.total_bytes(), self.total_bytes);
        }
        assert!(pool.evict_to_budget(self.total_bytes).is_empty());
        assert_eq!(
            pool.evict_to_budget(self.partial_budget),
            self.expected_evictions(self.partial_budget)
        );
    }
}
