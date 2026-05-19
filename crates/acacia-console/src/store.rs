use std::collections::{HashMap, VecDeque};

use serde::{Deserialize, Serialize};

use crate::entry::{LogEntry, LogLevel};

/// Per-level message counts, maintained incrementally on insert/evict.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct LevelCounts {
    pub verbose: u32,
    pub log: u32,
    pub warning: u32,
    pub error: u32,
    pub assert: u32,
}

impl LevelCounts {
    fn increment(&mut self, level: LogLevel) {
        match level {
            LogLevel::Verbose => self.verbose += 1,
            LogLevel::Log => self.log += 1,
            LogLevel::Warning => self.warning += 1,
            LogLevel::Error => self.error += 1,
            LogLevel::Assert => self.assert += 1,
        }
    }

    fn decrement(&mut self, level: LogLevel) {
        match level {
            LogLevel::Verbose => self.verbose = self.verbose.saturating_sub(1),
            LogLevel::Log => self.log = self.log.saturating_sub(1),
            LogLevel::Warning => self.warning = self.warning.saturating_sub(1),
            LogLevel::Error => self.error = self.error.saturating_sub(1),
            LogLevel::Assert => self.assert = self.assert.saturating_sub(1),
        }
    }
}

/// Ring-buffer log store. Single source of truth for all consumers.
pub struct LogStore {
    entries: VecDeque<LogEntry>,
    capacity: usize,
    next_id: u64,
    counts: LevelCounts,
    collapse_enabled: bool,
    /// Hash of (level, category, message) -> collapse count.
    collapse_map: HashMap<u64, u32>,
}

impl LogStore {
    pub fn new(capacity: usize) -> Self {
        Self {
            entries: VecDeque::with_capacity(capacity.min(1024)),
            capacity,
            next_id: 0,
            counts: LevelCounts::default(),
            collapse_enabled: false,
            collapse_map: HashMap::new(),
        }
    }

    /// Insert a new entry, assigning it the next monotonic ID.
    /// Returns the assigned ID.
    pub fn push(&mut self, mut entry: LogEntry) -> u64 {
        let id = self.next_id;
        self.next_id += 1;
        entry.id = id;

        // Evict oldest if at capacity.
        if self.entries.len() >= self.capacity {
            if let Some(evicted) = self.entries.pop_front() {
                self.counts.decrement(evicted.level);
            }
        }

        self.counts.increment(entry.level);

        // Update collapse map.
        if self.collapse_enabled {
            let hash = collapse_hash(&entry);
            *self.collapse_map.entry(hash).or_insert(0) += 1;
        }

        self.entries.push_back(entry);
        id
    }

    /// Return all entries with id > `since_id`.
    pub fn entries_since(&self, since_id: u64) -> Vec<&LogEntry> {
        self.entries.iter().filter(|e| e.id > since_id).collect()
    }

    /// Find an entry by exact ID.
    pub fn get(&self, id: u64) -> Option<&LogEntry> {
        // Binary search since IDs are monotonic.
        if self.entries.is_empty() {
            return None;
        }
        let first_id = self.entries.front()?.id;
        if id < first_id {
            return None;
        }
        let offset = (id - first_id) as usize;
        self.entries.get(offset).filter(|e| e.id == id)
    }

    /// Clear all entries and reset counts.
    pub fn clear(&mut self) {
        self.entries.clear();
        self.counts = LevelCounts::default();
        self.collapse_map.clear();
        // Do not reset next_id -- IDs must remain monotonic across clears.
    }

    pub fn counts(&self) -> &LevelCounts {
        &self.counts
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn capacity(&self) -> usize {
        self.capacity
    }

    pub fn next_id(&self) -> u64 {
        self.next_id
    }

    pub fn set_collapse_enabled(&mut self, enabled: bool) {
        self.collapse_enabled = enabled;
        if !enabled {
            self.collapse_map.clear();
        }
    }

    pub fn collapse_enabled(&self) -> bool {
        self.collapse_enabled
    }

    /// Get the collapse count for an entry. Returns 1 if collapse is disabled
    /// or the entry hash is not found.
    pub fn collapse_count(&self, entry: &LogEntry) -> u32 {
        if !self.collapse_enabled {
            return 1;
        }
        let hash = collapse_hash(entry);
        self.collapse_map.get(&hash).copied().unwrap_or(1)
    }
}

/// Compute a collapse identity hash from (level, category, message).
fn collapse_hash(entry: &LogEntry) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    std::mem::discriminant(&entry.level).hash(&mut hasher);
    entry.category.hash(&mut hasher);
    entry.message.hash(&mut hasher);
    hasher.finish()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::entry::{LogLevel, LogSource};

    fn make_entry(level: LogLevel, msg: &str) -> LogEntry {
        LogEntry {
            id: 0,
            timestamp_ms: 0.0,
            frame_number: 0,
            level,
            category: "Test".into(),
            message: msg.into(),
            source: LogSource::Engine,
            stack_trace: None,
            context_entity: None,
        }
    }

    #[test]
    fn capacity_invariant() {
        let mut store = LogStore::new(5);
        for i in 0..10 {
            store.push(make_entry(LogLevel::Log, &format!("msg {i}")));
        }
        assert_eq!(store.len(), 5);
        assert!(store.len() <= store.capacity());
    }

    #[test]
    fn eviction_updates_counts() {
        let mut store = LogStore::new(3);
        store.push(make_entry(LogLevel::Error, "e1"));
        store.push(make_entry(LogLevel::Error, "e2"));
        store.push(make_entry(LogLevel::Warning, "w1"));
        assert_eq!(store.counts().error, 2);
        assert_eq!(store.counts().warning, 1);

        // Push a Log entry, evicting the first Error.
        store.push(make_entry(LogLevel::Log, "l1"));
        assert_eq!(store.len(), 3);
        assert_eq!(store.counts().error, 1);
        assert_eq!(store.counts().log, 1);
    }

    #[test]
    fn entries_since() {
        let mut store = LogStore::new(100);
        store.push(make_entry(LogLevel::Log, "a"));
        store.push(make_entry(LogLevel::Log, "b"));
        store.push(make_entry(LogLevel::Log, "c"));

        let since = store.entries_since(0);
        assert_eq!(since.len(), 2);
        assert_eq!(since[0].message, "b");
        assert_eq!(since[1].message, "c");
    }

    #[test]
    fn clear_resets_counts_not_ids() {
        let mut store = LogStore::new(100);
        store.push(make_entry(LogLevel::Error, "e"));
        store.push(make_entry(LogLevel::Warning, "w"));
        let id_before = store.next_id();

        store.clear();
        assert!(store.is_empty());
        assert_eq!(store.counts().error, 0);
        assert_eq!(store.counts().warning, 0);
        assert_eq!(store.next_id(), id_before);
    }

    #[test]
    fn get_by_id() {
        let mut store = LogStore::new(100);
        let id0 = store.push(make_entry(LogLevel::Log, "first"));
        let id1 = store.push(make_entry(LogLevel::Log, "second"));

        assert_eq!(store.get(id0).unwrap().message, "first");
        assert_eq!(store.get(id1).unwrap().message, "second");
        assert!(store.get(999).is_none());
    }

    #[test]
    fn get_by_id_after_eviction() {
        let mut store = LogStore::new(2);
        let id0 = store.push(make_entry(LogLevel::Log, "a"));
        store.push(make_entry(LogLevel::Log, "b"));
        store.push(make_entry(LogLevel::Log, "c"));

        // id0 was evicted
        assert!(store.get(id0).is_none());
    }

    #[test]
    fn collapse_dedup() {
        let mut store = LogStore::new(100);
        store.set_collapse_enabled(true);

        store.push(make_entry(LogLevel::Log, "hello"));
        store.push(make_entry(LogLevel::Log, "hello"));
        store.push(make_entry(LogLevel::Log, "hello"));

        // All entries are still stored individually.
        assert_eq!(store.len(), 3);

        // But collapse count tracks duplicates.
        let last = store.entries_since(0).last().copied().unwrap();
        assert_eq!(store.collapse_count(last), 3);
    }

    #[test]
    fn id_monotonicity() {
        let mut store = LogStore::new(100);
        let mut prev_id = None;
        for i in 0..50 {
            let id = store.push(make_entry(LogLevel::Log, &format!("msg {i}")));
            if let Some(prev) = prev_id {
                assert!(id > prev, "IDs must be monotonically increasing");
            }
            prev_id = Some(id);
        }
    }
}
