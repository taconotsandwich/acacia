//! Where a [`LayoutTree`](super::LayoutTree) keeps its nodes: found by the
//! index of their [`Entity`] key, without hashing it.

use acacia_core::Entity;
use acacia_core::engine::EntityBits;
use std::collections::HashMap;

use super::LayoutNode;

const PAGE_BITS: u32 = 4;
const PAGE_LEN: usize = 1 << PAGE_BITS;

struct Stored {
    generation: u32,
    node: LayoutNode,
}

/// The nodes of one run of `PAGE_LEN` indices, held in the page itself. A
/// page is allocated with its first node and freed with its last, so the
/// memory follows the indices in use, not the highest one ever seen.
struct Page {
    live: usize,
    slots: [Option<Stored>; PAGE_LEN],
}

#[derive(Default)]
struct Table {
    pages: Vec<Option<Box<Page>>>,
}

impl Table {
    #[inline]
    fn slot(&self, index: usize) -> Option<&Stored> {
        self.pages.get(index >> PAGE_BITS)?.as_deref()?.slots[index % PAGE_LEN].as_ref()
    }

    #[inline]
    fn slot_mut(&mut self, index: usize) -> Option<&mut Stored> {
        self.pages.get_mut(index >> PAGE_BITS)?.as_deref_mut()?.slots[index % PAGE_LEN].as_mut()
    }

    /// Puts `stored` at `index` and returns what was there.
    fn put(&mut self, index: usize, stored: Stored) -> Option<Stored> {
        let page_index = index >> PAGE_BITS;
        if self.pages.len() <= page_index {
            self.pages.resize_with(page_index + 1, || None);
        }
        let page = self.pages[page_index].get_or_insert_with(|| {
            Box::new(Page {
                live: 0,
                slots: [const { None }; PAGE_LEN],
            })
        });
        let previous = page.slots[index % PAGE_LEN].replace(stored);
        if previous.is_none() {
            page.live += 1;
        }
        previous
    }

    /// Takes the node of `generation` out of `index`, when that is the one
    /// there.
    fn take(&mut self, index: usize, generation: u32) -> Option<Stored> {
        let page_index = index >> PAGE_BITS;
        let page = self.pages.get_mut(page_index)?.as_deref_mut()?;
        let slot = &mut page.slots[index % PAGE_LEN];
        if slot.as_ref()?.generation != generation {
            return None;
        }
        let stored = slot.take();
        page.live -= 1;
        if page.live == 0 {
            self.pages[page_index] = None;
            while matches!(self.pages.last(), Some(None)) {
                self.pages.pop();
            }
        }
        stored
    }
}

/// The nodes of a layout tree by their [`Entity`] key.
///
/// A key's index picks the node's place, in one table for entities and in
/// another for anonymous keys (generation 0), whose ids count up on their
/// own and would otherwise share places with entity indices. Two keys of one
/// index and different generations can both be live, when an entity's index
/// is used again before its node is removed: the place holds the node added
/// last, and `displaced` the others.
#[derive(Default)]
pub(super) struct NodeStore {
    entities: Table,
    anonymous: Table,
    displaced: HashMap<Entity, Stored>,
}

impl NodeStore {
    #[inline]
    pub(super) fn get(&self, key: Entity) -> Option<&LayoutNode> {
        let table = if key.generation() == 0 {
            &self.anonymous
        } else {
            &self.entities
        };
        match table.slot(key.index() as usize) {
            Some(stored) if stored.generation == key.generation() => Some(&stored.node),
            _ => self.displaced(key),
        }
    }

    #[inline]
    pub(super) fn get_mut(&mut self, key: Entity) -> Option<&mut LayoutNode> {
        let table = if key.generation() == 0 {
            &mut self.anonymous
        } else {
            &mut self.entities
        };
        match table.slot_mut(key.index() as usize) {
            Some(stored) if stored.generation == key.generation() => Some(&mut stored.node),
            _ => Self::displaced_mut(&mut self.displaced, key),
        }
    }

    fn table_mut(&mut self, key: Entity) -> &mut Table {
        if key.generation() == 0 {
            &mut self.anonymous
        } else {
            &mut self.entities
        }
    }

    #[cold]
    #[inline(never)]
    fn displaced(&self, key: Entity) -> Option<&LayoutNode> {
        self.displaced.get(&key).map(|stored| &stored.node)
    }

    #[cold]
    #[inline(never)]
    fn displaced_mut(displaced: &mut HashMap<Entity, Stored>, key: Entity) -> Option<&mut LayoutNode> {
        displaced.get_mut(&key).map(|stored| &mut stored.node)
    }

    pub(super) fn contains(&self, key: Entity) -> bool {
        self.get(key).is_some()
    }

    /// Stores `node` under `key`, in place of any node `key` already had.
    pub(super) fn insert(&mut self, key: Entity, node: LayoutNode) {
        if let Some(existing) = self.get_mut(key) {
            *existing = node;
            return;
        }
        let index = key.index() as usize;
        let stored = Stored {
            generation: key.generation(),
            node,
        };
        if let Some(other) = self.table_mut(key).put(index, stored) {
            self.displaced.insert(Entity::new(key.index(), other.generation), other);
        }
    }

    pub(super) fn remove(&mut self, key: Entity) -> Option<LayoutNode> {
        let taken = self.table_mut(key).take(key.index() as usize, key.generation());
        let stored = match taken {
            Some(stored) => stored,
            None => self.displaced.remove(&key)?,
        };
        Some(stored.node)
    }
}
