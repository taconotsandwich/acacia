use super::{
    playback::{NodeContent, Playback},
    target::ResolvedTarget,
};
use crate::id::SlotId;
use hashbrown::HashMap;
use smallvec::SmallVec;

type Key = (u64, u64);
type Writer = (SlotId, usize);

const NONE: u32 = u32::MAX;

/// A leaf's links into the index, one per physical word it writes.
pub(super) type OwnedEntries = SmallVec<[u32; 4]>;

struct Entry {
    key: Key,
    writer: Writer,
    previous: u32,
    /// The next writer of this word, or the next free slot once unlinked.
    next: u32,
}

/// Active writers per physical word, as one list per word threaded through a
/// single table. Admission only counts the words a root may write and grows the
/// table to fit, so a start touches no per-word state and activating cannot
/// allocate.
pub(super) struct OwnershipIndex {
    heads: HashMap<Key, u32>,
    entries: Vec<Entry>,
    free: u32,
    reserved: usize,
}

impl Default for OwnershipIndex {
    fn default() -> Self {
        Self {
            heads: HashMap::default(),
            entries: Vec::new(),
            free: NONE,
            reserved: 0,
        }
    }
}

impl OwnershipIndex {
    pub(super) fn insert(&mut self, playback: &mut Playback) {
        let mut keys = 0;
        for node in &mut playback.nodes {
            if let NodeContent::Leaf { target, .. } = &node.content {
                let count = target.ownership_key_count();
                node.owned_entries.reserve_exact(count);
                keys += count;
            }
        }
        playback.ownership_keys = keys;
        self.reserved += keys;
        self.entries
            .reserve(self.reserved.saturating_sub(self.entries.len()));
        self.heads
            .reserve(self.reserved.saturating_sub(self.heads.len()));
    }

    pub(super) fn remove(&mut self, playback: &mut Playback) {
        self.release(playback);
        self.reserved -= playback.ownership_keys;
    }

    pub(super) fn activate(
        &mut self,
        id: SlotId,
        node: usize,
        target: &ResolvedTarget,
        owned: &mut OwnedEntries,
    ) {
        for key in target.ownership_keys() {
            let head = self.heads.entry(key).or_insert(NONE);
            let next = *head;
            let entry = Entry {
                key,
                writer: (id, node),
                previous: NONE,
                next,
            };
            let index = if self.free == NONE {
                self.entries.push(entry);
                self.entries.len() as u32 - 1
            } else {
                let index = self.free;
                self.free = self.entries[index as usize].next;
                self.entries[index as usize] = entry;
                index
            };
            *head = index;
            if next != NONE {
                self.entries[next as usize].previous = index;
            }
            owned.push(index);
        }
    }

    pub(super) fn release(&mut self, playback: &mut Playback) {
        for node in &mut playback.nodes {
            for index in node.owned_entries.drain(..) {
                let Entry {
                    key,
                    previous,
                    next,
                    ..
                } = self.entries[index as usize];
                if previous != NONE {
                    self.entries[previous as usize].next = next;
                } else if next != NONE {
                    *self.heads.get_mut(&key).expect("linked word has a head") = next;
                } else {
                    self.heads.remove(&key);
                }
                if next != NONE {
                    self.entries[next as usize].previous = previous;
                }
                self.entries[index as usize].next = self.free;
                self.free = index;
            }
        }
    }

    pub(super) fn candidates<'a>(
        &'a self,
        target: &ResolvedTarget,
    ) -> impl Iterator<Item = Writer> + 'a {
        target.ownership_keys().flat_map(move |key| {
            let mut index = self.heads.get(&key).copied().unwrap_or(NONE);
            core::iter::from_fn(move || {
                let entry = self.entries.get(index as usize)?;
                index = entry.next;
                Some(entry.writer)
            })
        })
    }
}

#[cfg(all(test, feature = "dimension-3d"))]
#[path = "../tests/runtime/ownership_index.rs"]
mod tests;
