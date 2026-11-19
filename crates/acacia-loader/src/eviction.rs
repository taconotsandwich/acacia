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
    /// Accounted resident payload budget in MB. 0 = unlimited (default).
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
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct MemoryPressureEvent {
    pub current_usage_bytes: u64,
    pub budget_bytes: u64,
    pub overshoot_bytes: u64,
}

impl Event for MemoryPressureEvent {}

// ---------------------------------------------------------------------------
// LruPool
// ---------------------------------------------------------------------------

/// Tracks unreferenced assets in insertion order within each priority tier.
#[derive(Default)]
pub struct LruPool {
    tiers: [LinkedHashMap<AssetId, u64>; 4],
    total_bytes: u128,
}

impl LruPool {
    pub fn new() -> Self {
        Self::default()
    }

    /// Add an unreferenced asset to the pool.
    pub fn insert(&mut self, id: AssetId, size_bytes: u64, priority: PriorityTier) {
        if self.contains(id) {
            return;
        }
        self.tiers[priority as usize].insert(id, size_bytes);
        self.total_bytes += u128::from(size_bytes);
    }

    /// Remove an asset from the pool (e.g. re-referenced).
    /// Returns true if the asset was in the pool.
    pub fn remove(&mut self, id: AssetId) -> bool {
        for tier in &mut self.tiers {
            if let Some(size_bytes) = tier.remove(&id) {
                self.total_bytes -= u128::from(size_bytes);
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
        self.total_bytes.min(u128::from(u64::MAX)) as u64
    }

    /// Evict assets until the pool is at or below `budget_bytes`.
    /// Eviction order: Low priority first (FIFO within tier), then Normal,
    /// then High. Critical assets are never evicted.
    /// Returns the IDs of evicted assets.
    pub fn evict_to_budget(&mut self, budget_bytes: u64) -> Vec<AssetId> {
        if self.total_bytes <= u128::from(budget_bytes) {
            return Vec::new();
        }

        let mut evicted = Vec::new();
        for tier in &mut self.tiers[..PriorityTier::Critical as usize] {
            while self.total_bytes > u128::from(budget_bytes) {
                let Some((id, size_bytes)) = tier.pop_front() else {
                    break;
                };
                self.total_bytes -= u128::from(size_bytes);
                evicted.push(id);
            }
        }
        evicted
    }

    /// Refresh an existing allocation without changing FIFO order in its tier.
    pub(crate) fn refresh(&mut self, id: AssetId, size: u64, priority: PriorityTier) {
        if let Some(previous) = self.tiers[priority as usize].get_mut(&id) {
            self.total_bytes = self.total_bytes - u128::from(*previous) + u128::from(size);
            *previous = size;
        } else {
            self.remove(id);
            self.insert(id, size, priority);
        }
    }

    pub(crate) fn retain(&mut self, mut keep: impl FnMut(AssetId) -> bool) {
        for tier in &mut self.tiers {
            tier.retain(|id, size| {
                if keep(*id) {
                    true
                } else {
                    self.total_bytes -= u128::from(*size);
                    false
                }
            });
        }
    }

    pub(crate) fn pop_candidate(&mut self) -> Option<AssetId> {
        for tier in &mut self.tiers[..PriorityTier::Critical as usize] {
            if let Some((id, size)) = tier.pop_front() {
                self.total_bytes -= u128::from(size);
                return Some(id);
            }
        }
        None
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

#[cfg(test)]
#[path = "tests/budget.rs"]
mod budget_tests;
