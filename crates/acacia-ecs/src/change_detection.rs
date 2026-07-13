use std::sync::atomic::{AtomicU64, Ordering};

use acacia_core::Entity;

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
}

impl ComponentChangeTrackers {
    pub(crate) const fn new() -> Self {
        Self {
            added: Vec::new(),
            changed: Vec::new(),
        }
    }

    #[cfg(test)]
    pub(crate) fn len(&self) -> usize {
        debug_assert_eq!(self.added.len(), self.changed.len());
        self.added.len()
    }

    pub(crate) fn push(&mut self, change: RowChange) {
        self.added.push(AtomicU64::new(change.added.0));
        self.changed.push(AtomicU64::new(change.changed.0));
    }

    pub(crate) fn get(&self, row: usize) -> RowChange {
        RowChange {
            added: ChangeCursor(self.added[row].load(Ordering::Relaxed)),
            changed: ChangeCursor(self.changed[row].load(Ordering::Relaxed)),
        }
    }

    pub(crate) fn mark_changed(&self, row: usize, cursor: ChangeCursor) {
        self.changed[row].store(cursor.0, Ordering::Release);
    }

    pub(crate) fn changed_slots(&self) -> &[AtomicU64] {
        &self.changed
    }

    pub(crate) fn swap_remove(&mut self, row: usize) {
        self.added.swap_remove(row);
        self.changed.swap_remove(row);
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
        }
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
}
