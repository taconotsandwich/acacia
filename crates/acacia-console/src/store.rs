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
#[path = "tests/store/mod.rs"]
mod tests;
