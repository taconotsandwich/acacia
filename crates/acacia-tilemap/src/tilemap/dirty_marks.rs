//! Revision-stamped dirty marks over a tilemap's cells, keyed by the region a
//! consumer rebuilds as a unit: a collision chunk or a GPU grid row.

#[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
use std::sync::atomic::{AtomicU64, Ordering};

/// What changed since an observed tilemap revision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum DirtyInvalidation<K> {
    None,
    All,
    Keys(Vec<K>),
}

#[derive(Debug, Clone)]
pub(crate) struct DirtyMarks<K> {
    all_revision: u64,
    /// Sorted by key, one entry per key, stamped with its latest revision.
    marks: Vec<(K, u64)>,
}

impl<K: Copy + Ord> DirtyMarks<K> {
    pub(crate) fn all(revision: u64) -> Self {
        Self {
            all_revision: revision,
            marks: Vec::new(),
        }
    }

    pub(crate) fn mark_all(&mut self, revision: u64) {
        self.all_revision = revision;
        self.marks.clear();
    }

    pub(crate) fn mark(&mut self, key: K, revision: u64) {
        match self.marks.binary_search_by_key(&key, |(marked, _)| *marked) {
            Ok(index) => self.marks[index].1 = revision,
            Err(index) => self.marks.insert(index, (key, revision)),
        }
    }

    pub(crate) fn since(&self, revision: u64) -> DirtyInvalidation<K> {
        if revision_is_newer(self.all_revision, revision) {
            return DirtyInvalidation::All;
        }

        let keys: Vec<_> = self
            .marks
            .iter()
            .filter(|(_, marked)| revision_is_newer(*marked, revision))
            .map(|(key, _)| *key)
            .collect();
        if keys.is_empty() {
            DirtyInvalidation::None
        } else {
            DirtyInvalidation::Keys(keys)
        }
    }
}

/// True when `candidate` comes after `observed` on the wrapping revision
/// counter.
fn revision_is_newer(candidate: u64, observed: u64) -> bool {
    let distance = candidate.wrapping_sub(observed);
    distance != 0 && distance <= u64::MAX / 2
}

/// The history a tilemap value's revisions and marks belong to. Building or
/// cloning a tilemap starts a new one: a clone's later edits are not the
/// original's, and a tilemap that replaces another reuses its revision
/// numbers, so marks answer only for revisions of their own history.
#[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
#[derive(Debug)]
pub(crate) struct DirtyHistory(u64);

#[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
impl DirtyHistory {
    pub(crate) fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        Self(NEXT.fetch_add(1, Ordering::Relaxed))
    }

    pub(crate) fn id(&self) -> u64 {
        self.0
    }
}

#[cfg(any(feature = "render", feature = "physics-2d", feature = "lighting-2d"))]
impl Clone for DirtyHistory {
    fn clone(&self) -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "../tests/tilemap/dirty_marks/mod.rs"]
mod tests;
