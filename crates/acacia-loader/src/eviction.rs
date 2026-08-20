use acacia_core::AssetId;
use acacia_ecs::{Event, Resource};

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

struct PoolEntry {
    id: AssetId,
    entered_order: u64,
    size_bytes: u32,
    priority: PriorityTier,
}

/// Tracks unreferenced assets in LRU order, evicting by priority tier
/// when the pool exceeds its byte budget.
#[derive(Default)]
pub struct LruPool {
    entries: Vec<PoolEntry>,
    total_bytes: u64,
    next_order: u64,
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
        self.total_bytes += size_bytes as u64;
        let entered_order = self.next_order;
        self.next_order = self.next_order.wrapping_add(1);
        self.entries.push(PoolEntry {
            id,
            entered_order,
            size_bytes,
            priority,
        });
    }

    /// Remove an asset from the pool (e.g. re-referenced).
    /// Returns true if the asset was in the pool.
    pub fn remove(&mut self, id: AssetId) -> bool {
        if let Some(pos) = self.entries.iter().position(|e| e.id == id) {
            let entry = self.entries.swap_remove(pos);
            self.total_bytes -= entry.size_bytes as u64;
            true
        } else {
            false
        }
    }

    /// Check if the pool contains an asset.
    pub fn contains(&self, id: AssetId) -> bool {
        self.entries.iter().any(|e| e.id == id)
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

        // Sort by (priority ASC, insertion order ASC) so lowest priority + oldest are first.
        self.entries.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then(a.entered_order.cmp(&b.entered_order))
        });

        let mut evicted = Vec::new();
        let mut i = 0;
        while i < self.entries.len() && self.total_bytes > budget_bytes {
            if self.entries[i].priority == PriorityTier::Critical {
                i += 1;
                continue;
            }
            let entry = self.entries.remove(i);
            self.total_bytes -= entry.size_bytes as u64;
            evicted.push(entry.id);
            // Don't increment i since remove shifted elements down.
        }
        evicted
    }

    /// Number of assets in the pool.
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }
}

// ---------------------------------------------------------------------------
// Tests
// ---------------------------------------------------------------------------

#[cfg(test)]
#[path = "tests/eviction/mod.rs"]
mod tests;
