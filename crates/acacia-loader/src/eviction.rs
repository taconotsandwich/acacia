use acacia_core::AssetId;
use acacia_ecs::{Event, Resource};
use hashlink::LinkedHashMap;

// ---------------------------------------------------------------------------
// PriorityTier
// ---------------------------------------------------------------------------

/// Eviction priority for assets. Lower tiers are evicted first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u8)]
pub enum PriorityTier {
    Low = 0,
    Normal = 1,
    High = 2,
    Critical = 3,
}

// ---------------------------------------------------------------------------
// AssetMemoryConfig
// ---------------------------------------------------------------------------

/// Configuration for the asset memory budget and eviction pool.
pub struct AssetMemoryConfig {
    /// Total memory budget in MB. 0 = unlimited (default).
    pub budget_mb: u32,
    /// Max memory for unreferenced assets in MB before eviction starts.
    pub unreferenced_pool_mb: u32,
}

impl Default for AssetMemoryConfig {
    fn default() -> Self {
        AssetMemoryConfig {
            budget_mb: 0,
            unreferenced_pool_mb: 256,
        }
    }
}

impl Resource for AssetMemoryConfig {}

// ---------------------------------------------------------------------------
// MemoryPressureEvent
// ---------------------------------------------------------------------------

/// Emitted when eviction cannot bring memory usage under budget.
#[derive(Debug, Clone)]
pub struct MemoryPressureEvent {
    pub current_usage_bytes: u64,
    pub budget_bytes: u64,
    pub overshoot_bytes: u64,
}

impl Event for MemoryPressureEvent {}

// ---------------------------------------------------------------------------
// LruPool
// ---------------------------------------------------------------------------

/// Tracks unreferenced assets in LRU order, evicting by priority tier
/// when the pool exceeds its byte budget.
#[derive(Default)]
pub struct LruPool {
    tiers: [LinkedHashMap<AssetId, u32>; 4],
    total_bytes: u64,
}

impl LruPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an unreferenced asset to the pool.
    pub fn insert(&mut self, id: AssetId, size_bytes: u32, priority: PriorityTier) {
        if self.contains(id) {
            return;
        }
        self.tiers[priority as usize].insert(id, size_bytes);
        self.total_bytes += u64::from(size_bytes);
    }

    /// Remove an asset from the pool (e.g. re-referenced).
    /// Returns true if the asset was in the pool.
    pub fn remove(&mut self, id: AssetId) -> bool {
        for tier in &mut self.tiers {
            if let Some(size_bytes) = tier.remove(&id) {
                self.total_bytes -= u64::from(size_bytes);
                return true;
            }
        }
        false
    }

    /// Check if the pool contains an asset.
    pub fn contains(&self, id: AssetId) -> bool {
        self.tiers.iter().any(|tier| tier.contains_key(&id))
    }

    /// Total bytes tracked by the pool.
    pub fn total_bytes(&self) -> u64 {
        self.total_bytes
    }

    /// Evict assets until the pool is at or below `budget_bytes`.
    /// Eviction order: Low priority first (LRU within tier), then Normal,
    /// then High. Critical assets are never evicted.
    /// Returns the IDs of evicted assets.
    pub fn evict_to_budget(&mut self, budget_bytes: u64) -> Vec<AssetId> {
        if self.total_bytes <= budget_bytes {
            return Vec::new();
        }

        let mut evicted = Vec::new();
        for tier in &mut self.tiers[..PriorityTier::Critical as usize] {
            while self.total_bytes > budget_bytes {
                let Some((id, size_bytes)) = tier.pop_front() else {
                    break;
                };
                self.total_bytes -= u64::from(size_bytes);
                evicted.push(id);
            }
        }
        evicted
    }

    /// Number of assets in the pool.
    pub fn len(&self) -> usize {
        self.tiers.iter().map(LinkedHashMap::len).sum()
    }

    pub fn is_empty(&self) -> bool {
        self.tiers.iter().all(LinkedHashMap::is_empty)
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/eviction/mod.rs"]
mod tests;
