use alloc::vec::Vec;
use core::sync::atomic::{AtomicU64, Ordering};

use acacia_core::Entity;

use crate::archetype::{ActivityBits, RowActivation};

pub(crate) const CHANGE_CHUNK_ROWS: usize = 64;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[cfg_attr(kani, derive(kani::Arbitrary))]
pub struct ChangeCursor(u64);

impl ChangeCursor {
    pub const START: Self = Self(0);

    pub(crate) const fn from_raw(value: u64) -> Self {
        Self(value)
    }

    pub const fn value(self) -> u64 {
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
        assert!(cursor >= self.cursor, "change readers cannot move backwards");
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

    /// `next` for a caller holding the world exclusively, without a locked add.
    #[inline]
    pub(crate) fn next_exclusive(&mut self) -> ChangeCursor {
        let current = self.current.get_mut();
        assert_ne!(*current, u64::MAX, "change cursor exhausted");
        *current += 1;
        ChangeCursor(*current)
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct RowChange {
    pub(crate) added: ChangeCursor,
    pub(crate) changed: ChangeCursor,
}

/// Everything a column tracks for one row, carried across archetype moves.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct ColumnRow {
    pub(crate) change: RowChange,
    pub(crate) disabled: bool,
    pub(crate) activation: RowActivation,
    /// The column's [`ComponentChangeTrackers::inactive_flip`].
    pub(crate) inactive_flip: ChangeCursor,
}

/// Per-row state of one component column: change stamps, and whether the
/// component is enabled with the stamps of its activity flips.
pub(crate) struct ComponentChangeTrackers {
    added: Vec<AtomicU64>,
    changed: Vec<AtomicU64>,
    chunk_added_max: Vec<AtomicU64>,
    chunk_changed_max: Vec<AtomicU64>,
    /// No chunk's maximum is past these, so a scan leaves a settled column
    /// after one read.
    added_max: AtomicU64,
    changed_max: AtomicU64,
    activity: ActivityBits,
    /// When the enable bit of an inactive row was last set, by a flip or by
    /// adding the component, in this column or in one a row came from. That
    /// changes no activity, so the row has no stamp of it.
    inactive_flip: ChangeCursor,
}

impl ComponentChangeTrackers {
    pub(crate) fn new() -> Self {
        Self {
            added: Vec::new(),
            changed: Vec::new(),
            chunk_added_max: Vec::new(),
            chunk_changed_max: Vec::new(),
            added_max: AtomicU64::new(0),
            changed_max: AtomicU64::new(0),
            activity: ActivityBits::default(),
            inactive_flip: ChangeCursor::START,
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        debug_assert_eq!(self.added.len(), self.changed.len());
        self.added.len()
    }

    /// Push a row whose component starts enabled.
    pub(crate) fn push(&mut self, change: RowChange) {
        self.push_moved(ColumnRow {
            change,
            disabled: false,
            activation: RowActivation::default(),
            inactive_flip: ChangeCursor::START,
        });
    }

    /// Push a row moved from another table's column.
    pub(crate) fn push_moved(&mut self, row: ColumnRow) {
        self.activity.push(row.disabled, row.activation);
        self.inactive_flip = self.inactive_flip.max(row.inactive_flip);
        let change = row.change;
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
        let added_max = self.added_max.get_mut();
        *added_max = (*added_max).max(change.added.0);
        let changed_max = self.changed_max.get_mut();
        *changed_max = (*changed_max).max(change.changed.0);
    }

    pub(crate) fn get(&self, row: usize) -> RowChange {
        RowChange {
            added: ChangeCursor(self.added[row].load(Ordering::Relaxed)),
            changed: ChangeCursor(self.changed[row].load(Ordering::Relaxed)),
        }
    }

    pub(crate) fn column_row(&self, row: usize) -> ColumnRow {
        ColumnRow {
            change: self.get(row),
            disabled: self.activity.inactive(row),
            activation: self.activity.activation(row),
            inactive_flip: self.inactive_flip,
        }
    }

    pub(crate) fn stamp_inactive_flip(&mut self, cursor: ChangeCursor) {
        self.inactive_flip = cursor;
    }

    /// Whether the enable bit of an inactive row can have flipped inside
    /// `read`.
    pub(crate) fn inactive_flip_may_match(&self, read: ChangeRead) -> bool {
        self.inactive_flip > read.after()
    }

    /// Enable state of the component per row. A set bit means disabled.
    pub(crate) fn activity(&self) -> &ActivityBits {
        &self.activity
    }

    pub(crate) fn activity_mut(&mut self) -> &mut ActivityBits {
        &mut self.activity
    }

    pub(crate) fn mark_changed(&self, row: usize, cursor: ChangeCursor) {
        self.changed[row].store(cursor.0, Ordering::Release);
        // A mutable walk marks every row of a chunk with one cursor; only the
        // first needs the read-modify-write, and only the first chunk's first
        // that of the column. Readers of this column run after the writer by
        // schedule order, not by these atomics.
        let chunk_max = &self.chunk_changed_max[row / CHANGE_CHUNK_ROWS];
        if chunk_max.load(Ordering::Relaxed) < cursor.0 {
            chunk_max.fetch_max(cursor.0, Ordering::Release);
            if self.changed_max.load(Ordering::Relaxed) < cursor.0 {
                self.changed_max.fetch_max(cursor.0, Ordering::Release);
            }
        }
    }

    pub(crate) fn swap_remove(&mut self, row: usize) {
        self.activity.swap_remove(row);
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
        let settled = !self.added_may_match(read) && !self.changed_may_match(read);
        ComponentChangeChunkIter {
            trackers: self,
            after: read.after().0,
            next_chunk: if settled { self.chunk_added_max.len() } else { 0 },
        }
    }

    /// Whether any row can have been added inside `read`.
    pub(crate) fn added_may_match(&self, read: ChangeRead) -> bool {
        self.added_max.load(Ordering::Acquire) > read.after().0
    }

    /// Whether any row can have been changed inside `read`.
    pub(crate) fn changed_may_match(&self, read: ChangeRead) -> bool {
        self.changed_max.load(Ordering::Acquire) > read.after().0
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
            added_max: AtomicU64::new(self.added_max.load(Ordering::Relaxed)),
            changed_max: AtomicU64::new(self.changed_max.load(Ordering::Relaxed)),
            activity: self.activity.clone(),
            inactive_flip: self.inactive_flip,
        }
    }
}

pub(crate) struct ComponentChangeChunkIter<'a> {
    trackers: &'a ComponentChangeTrackers,
    after: u64,
    next_chunk: usize,
}

impl Iterator for ComponentChangeChunkIter<'_> {
    type Item = core::ops::Range<usize>;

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
#[path = "tests/change_detection/mod.rs"]
mod tests;
