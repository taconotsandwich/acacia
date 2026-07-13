use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::Entity;

pub(crate) const CHANGE_CHUNK_ROWS: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct ChangeCursor(u64);

impl ChangeCursor {
    pub const START: Self = Self(0);

    pub const fn get(self) -> u64 {
        self.0
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ChangeRead {
    after: ChangeCursor,
    through: ChangeCursor,
}

impl ChangeRead {
    pub(crate) const fn new(after: ChangeCursor, through: ChangeCursor) -> Self {
        Self { after, through }
    }

    pub const fn after(self) -> ChangeCursor {
        self.after
    }

    pub const fn through(self) -> ChangeCursor {
        self.through
    }

    pub const fn contains(self, cursor: ChangeCursor) -> bool {
        cursor.0 > self.after.0 && cursor.0 <= self.through.0
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ChangeReader {
    cursor: ChangeCursor,
}

impl ChangeReader {
    pub const fn from_start() -> Self {
        Self {
            cursor: ChangeCursor::START,
        }
    }

    pub const fn from_cursor(cursor: ChangeCursor) -> Self {
        Self { cursor }
    }

    pub const fn cursor(&self) -> ChangeCursor {
        self.cursor
    }

    pub fn advance_to(&mut self, cursor: ChangeCursor) {
        assert!(
            cursor >= self.cursor,
            "change readers cannot move backwards"
        );
        self.cursor = cursor;
    }

    pub fn commit(&mut self, read: ChangeRead) {
        assert_eq!(
            read.after, self.cursor,
            "change read does not begin at this reader's cursor"
        );
        self.advance_to(read.through);
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ComponentChange {
    pub entity: Entity,
    pub added: bool,
    pub changed: bool,
}

pub(crate) struct ChangeClock {
    current: AtomicU64,
}

impl ChangeClock {
    pub(crate) const fn new() -> Self {
        Self {
            current: AtomicU64::new(0),
        }
    }

    pub(crate) const fn from_cursor(cursor: ChangeCursor) -> Self {
        Self {
            current: AtomicU64::new(cursor.0),
        }
    }

    pub(crate) fn current(&self) -> ChangeCursor {
        ChangeCursor(self.current.load(Ordering::Acquire))
    }

    pub(crate) fn next(&self) -> ChangeCursor {
        let previous = self.current.fetch_add(1, Ordering::AcqRel);
        assert_ne!(previous, u64::MAX, "change cursor exhausted");
        ChangeCursor(previous + 1)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowChange {
    pub(crate) added: ChangeCursor,
    pub(crate) changed: ChangeCursor,
}

pub(crate) struct ComponentChangeTrackers {
    added: Vec<AtomicU64>,
    changed: Vec<AtomicU64>,
    chunk_added_max: Vec<AtomicU64>,
    chunk_changed_max: Vec<AtomicU64>,
}

impl ComponentChangeTrackers {
    pub(crate) const fn new() -> Self {
        Self {
            added: Vec::new(),
            changed: Vec::new(),
            chunk_added_max: Vec::new(),
            chunk_changed_max: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        debug_assert_eq!(self.added.len(), self.changed.len());
        self.added.len()
    }

    pub(crate) fn push(&mut self, change: RowChange) {
        let row = self.added.len();
        let chunk = row / CHANGE_CHUNK_ROWS;
        if chunk == self.chunk_added_max.len() {
            self.chunk_added_max.push(AtomicU64::new(0));
            self.chunk_changed_max.push(AtomicU64::new(0));
        }
        self.added.push(AtomicU64::new(change.added.0));
        self.changed.push(AtomicU64::new(change.changed.0));
        self.chunk_added_max[chunk].fetch_max(change.added.0, Ordering::Release);
        self.chunk_changed_max[chunk].fetch_max(change.changed.0, Ordering::Release);
    }

    pub(crate) fn get(&self, row: usize) -> RowChange {
        RowChange {
            added: ChangeCursor(self.added[row].load(Ordering::Relaxed)),
            changed: ChangeCursor(self.changed[row].load(Ordering::Relaxed)),
        }
    }

    pub(crate) fn mark_changed(&self, row: usize, cursor: ChangeCursor) {
        self.changed[row].store(cursor.0, Ordering::Release);
        self.chunk_changed_max[row / CHANGE_CHUNK_ROWS].fetch_max(cursor.0, Ordering::Release);
    }

    pub(crate) fn swap_remove(&mut self, row: usize) {
        self.added.swap_remove(row);
        self.changed.swap_remove(row);
        if row < self.added.len() {
            let moved = self.get(row);
            let chunk = row / CHANGE_CHUNK_ROWS;
            self.chunk_added_max[chunk].fetch_max(moved.added.0, Ordering::Release);
            self.chunk_changed_max[chunk].fetch_max(moved.changed.0, Ordering::Release);
        }
        let chunk_len = self.added.len().div_ceil(CHANGE_CHUNK_ROWS);
        self.chunk_added_max.truncate(chunk_len);
        self.chunk_changed_max.truncate(chunk_len);
    }

    pub(crate) fn candidate_chunks(&self, read: ChangeRead) -> ComponentChangeChunkIter<'_> {
        ComponentChangeChunkIter {
            trackers: self,
            after: read.after().0,
            next_chunk: 0,
        }
    }

    pub(crate) fn added_chunk_may_match(&self, chunk: usize, read: ChangeRead) -> bool {
        self.chunk_added_max
            .get(chunk)
            .is_some_and(|max| max.load(Ordering::Acquire) > read.after().0)
    }

    pub(crate) fn changed_chunk_may_match(&self, chunk: usize, read: ChangeRead) -> bool {
        self.chunk_changed_max
            .get(chunk)
            .is_some_and(|max| max.load(Ordering::Acquire) > read.after().0)
    }

    pub(crate) fn clone_deep(&self) -> Self {
        Self {
            added: self
                .added
                .iter()
                .map(|value| AtomicU64::new(value.load(Ordering::Relaxed)))
                .collect(),
            changed: self
                .changed
                .iter()
                .map(|value| AtomicU64::new(value.load(Ordering::Relaxed)))
                .collect(),
            chunk_added_max: self
                .chunk_added_max
                .iter()
                .map(|value| AtomicU64::new(value.load(Ordering::Relaxed)))
                .collect(),
            chunk_changed_max: self
                .chunk_changed_max
                .iter()
                .map(|value| AtomicU64::new(value.load(Ordering::Relaxed)))
                .collect(),
        }
    }
}

pub(crate) struct ComponentChangeChunkIter<'a> {
    trackers: &'a ComponentChangeTrackers,
    after: u64,
    next_chunk: usize,
}

impl Iterator for ComponentChangeChunkIter<'_> {
    type Item = std::ops::Range<usize>;

    fn next(&mut self) -> Option<Self::Item> {
        while self.next_chunk < self.trackers.chunk_added_max.len() {
            let chunk = self.next_chunk;
            self.next_chunk += 1;
            let added = self.trackers.chunk_added_max[chunk].load(Ordering::Acquire);
            let changed = self.trackers.chunk_changed_max[chunk].load(Ordering::Acquire);
            if added <= self.after && changed <= self.after {
                continue;
            }
            let start = chunk * CHANGE_CHUNK_ROWS;
            let end = ((chunk + 1) * CHANGE_CHUNK_ROWS).min(self.trackers.added.len());
            return Some(start..end);
        }
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn readers_commit_independently() {
        let clock = ChangeClock::new();
        let first = clock.next();
        let read = ChangeRead::new(ChangeCursor::START, first);
        let mut a = ChangeReader::from_start();
        let mut b = ChangeReader::from_start();

        assert!(read.contains(first));
        a.commit(read);

        assert_eq!(a.cursor(), first);
        assert_eq!(b.cursor(), ChangeCursor::START);
        b.commit(read);
        assert_eq!(b.cursor(), first);
    }

    #[test]
    fn trackers_shrink_with_rows() {
        let mut trackers = ComponentChangeTrackers::new();
        trackers.push(RowChange {
            added: ChangeCursor(1),
            changed: ChangeCursor::START,
        });
        trackers.push(RowChange {
            added: ChangeCursor(2),
            changed: ChangeCursor(3),
        });

        trackers.swap_remove(0);

        assert_eq!(trackers.len(), 1);
        assert_eq!(
            trackers.get(0),
            RowChange {
                added: ChangeCursor(2),
                changed: ChangeCursor(3),
            }
        );
    }

    #[test]
    fn candidate_chunks_skip_rows_older_than_reader() {
        let mut trackers = ComponentChangeTrackers::new();
        for row in 0..(CHANGE_CHUNK_ROWS * 3) {
            trackers.push(RowChange {
                added: ChangeCursor((row < CHANGE_CHUNK_ROWS) as u64),
                changed: ChangeCursor::START,
            });
        }
        trackers.mark_changed(CHANGE_CHUNK_ROWS * 2 + 3, ChangeCursor(9));

        let chunks: Vec<_> = trackers
            .candidate_chunks(ChangeRead::new(ChangeCursor(1), ChangeCursor(9)))
            .collect();
        assert_eq!(
            chunks,
            vec![(CHANGE_CHUNK_ROWS * 2)..(CHANGE_CHUNK_ROWS * 3)]
        );
    }

    #[test]
    fn added_and_changed_chunk_summaries_are_independent() {
        let mut trackers = ComponentChangeTrackers::new();
        trackers.push(RowChange {
            added: ChangeCursor(5),
            changed: ChangeCursor::START,
        });

        let addition = ChangeRead::new(ChangeCursor(4), ChangeCursor(5));
        assert!(trackers.added_chunk_may_match(0, addition));
        assert!(!trackers.changed_chunk_may_match(0, addition));

        trackers.mark_changed(0, ChangeCursor(6));
        let mutation = ChangeRead::new(ChangeCursor(5), ChangeCursor(6));
        assert!(!trackers.added_chunk_may_match(0, mutation));
        assert!(trackers.changed_chunk_may_match(0, mutation));
    }

    #[test]
    fn chunk_summary_is_conservative_past_read_through() {
        let mut trackers = ComponentChangeTrackers::new();
        trackers.push(RowChange {
            added: ChangeCursor(5),
            changed: ChangeCursor(5),
        });
        trackers.push(RowChange {
            added: ChangeCursor(20),
            changed: ChangeCursor(20),
        });

        let read = ChangeRead::new(ChangeCursor(4), ChangeCursor(10));
        assert!(trackers.added_chunk_may_match(0, read));
        assert!(trackers.changed_chunk_may_match(0, read));
    }
}
