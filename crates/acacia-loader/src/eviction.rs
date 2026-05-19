use std::time::Instant;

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
    entered_at: Instant,
    size_bytes: u32,
    priority: PriorityTier,
}

/// Tracks unreferenced assets in LRU order, evicting by priority tier
/// when the pool exceeds its byte budget.
#[derive(Default)]
pub struct LruPool {
    entries: Vec<PoolEntry>,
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
        self.total_bytes += size_bytes as u64;
        self.entries.push(PoolEntry {
            id,
            entered_at: Instant::now(),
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

        // Sort by (priority ASC, entered_at ASC) so lowest priority + oldest are first.
        self.entries.sort_by(|a, b| {
            a.priority
                .cmp(&b.priority)
                .then(a.entered_at.cmp(&b.entered_at))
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
mod tests {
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
        // Small delay so timestamps differ.
        std::thread::sleep(std::time::Duration::from_millis(1));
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
}
