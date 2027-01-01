//! The slot table and parry BVH behind both BVH trees, written once over
//! [`BvhSpace`].

use alloc::vec::Vec;

use super::parry::BvhSpace;
use crate::handle::{BvhHandle, FIRST_GENERATION, next_generation};

/// One stored element. Slots are addressed by stable `u32` indices so that
/// `BvhHandle` survives reuse of unrelated slots.
struct Slot<S: BvhSpace, T> {
    bounds: S::Bounds,
    value: Option<T>,
    generation: u32,
    alive: bool,
}

/// Elements with bounds in one [`BvhSpace`], indexed by that dimension's
/// parry BVH. Every mutation rebuilds the BVH, so queries always walk a tree
/// in sync with the slot table.
pub(super) struct BvhStore<S: BvhSpace, T> {
    pub(super) bvh: S::Bvh,
    slots: Vec<Slot<S, T>>,
    free_slots: Vec<u32>,
    live: usize,
    /// Maps the compact leaf key handed to parry during the last rebuild back
    /// to the stable slot index. Index `k` (the parry leaf key) holds the slot
    /// that the `k`-th live element occupies. See [`BvhStore::rebuild`].
    leaf_to_slot: Vec<u32>,
}

impl<S: BvhSpace, T> BvhStore<S, T> {
    pub(super) fn empty() -> Self {
        Self {
            bvh: S::Bvh::default(),
            slots: Vec::new(),
            free_slots: Vec::new(),
            live: 0,
            leaf_to_slot: Vec::new(),
        }
    }

    /// A store holding `elements`, built with one rebuild.
    pub(super) fn build(elements: impl IntoIterator<Item = (S::Bounds, T)>) -> Self {
        let mut store = Self::empty();
        for (bounds, value) in elements {
            store.push_slot(bounds, value);
        }
        store.rebuild();
        store
    }

    pub(super) fn insert(&mut self, bounds: S::Bounds, value: T) -> BvhHandle {
        let (index, generation) = self.push_slot(bounds, value);
        self.rebuild();
        BvhHandle::new(index, generation)
    }

    /// Inserts every element, then rebuilds once if there was any.
    pub(super) fn insert_batch(&mut self, elements: impl IntoIterator<Item = (S::Bounds, T)>) {
        let mut any = false;
        for (bounds, value) in elements {
            self.push_slot(bounds, value);
            any = true;
        }
        if any {
            self.rebuild();
        }
    }

    pub(super) fn remove(&mut self, handle: BvhHandle) -> Option<T> {
        let idx = handle.index() as usize;
        let slot = self.slots.get_mut(idx)?;
        if !slot.alive || slot.generation != handle.generation() {
            return None;
        }
        let value = slot.value.take();
        slot.alive = false;
        self.free_slots.push(handle.index());
        self.live -= 1;
        self.rebuild();
        value
    }

    /// Moves the element of `handle`; `false` when the handle is stale.
    pub(super) fn update(&mut self, handle: BvhHandle, new_bounds: S::Bounds) -> bool {
        let idx = handle.index() as usize;
        let Some(slot) = self.slots.get_mut(idx) else {
            return false;
        };
        if !slot.alive || slot.generation != handle.generation() {
            return false;
        }
        slot.bounds = new_bounds;
        self.rebuild();
        true
    }

    /// Frees every slot and keeps its generation, so a handle from before the
    /// clear stays stale once the slot is used again.
    pub(super) fn clear(&mut self) {
        for slot in &mut self.slots {
            slot.alive = false;
            slot.value = None;
        }
        self.free_slots.clear();
        self.free_slots.extend((0..self.slots.len() as u32).rev());
        self.live = 0;
        self.bvh = S::Bvh::default();
        self.leaf_to_slot.clear();
    }

    pub(super) fn len(&self) -> usize {
        self.live
    }

    pub(super) fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Rebuilds the parry BVH from the live slots.
    pub(super) fn rebuild(&mut self) {
        if self.live == 0 {
            self.bvh = S::Bvh::default();
            self.leaf_to_slot.clear();
            return;
        }
        // Feed parry *compact* leaf keys `0..live`, not the sparse slot indices.
        // `Bvh::from_iter`'s 1- and 2-leaf fast paths assume contiguous keys
        // starting at 0 (they write `leaf_node_indices[0]`/`[1]` regardless of
        // the keys actually inserted), and parry sizes its internal `VecMap` by
        // the maximum key. Passing a sparse slot index there panics ("key not
        // present") when only one or two elements survive, and bloats the map
        // otherwise. `leaf_to_slot` records key -> slot so queries can recover
        // the stable slot the element lives in.
        let mut leaf_to_slot: Vec<u32> = Vec::with_capacity(self.live);
        let mut leaves = Vec::with_capacity(self.live);
        for (slot_idx, slot) in self.slots.iter().enumerate() {
            if slot.alive {
                leaves.push((leaf_to_slot.len(), slot.bounds));
                leaf_to_slot.push(slot_idx as u32);
            }
        }
        self.bvh = S::build_bvh(leaves);
        self.leaf_to_slot = leaf_to_slot;
    }

    /// The bounds and value behind a parry leaf key (compact, assigned during
    /// the last rebuild). `None` if the key is outside the last rebuild or
    /// its slot is no longer alive.
    pub(super) fn leaf(&self, leaf_key: u32) -> Option<(&S::Bounds, &T)> {
        let slot_idx = *self.leaf_to_slot.get(leaf_key as usize)?;
        let slot = self.slots.get(slot_idx as usize).filter(|s| s.alive)?;
        Some((&slot.bounds, slot.value.as_ref()?))
    }

    /// Allocates a slot (recycling a free one when available) and stores the
    /// bounds and value. Returns `(index, generation)`. Does **not** rebuild
    /// the BVH: the caller is responsible for that.
    fn push_slot(&mut self, bounds: S::Bounds, value: T) -> (u32, u32) {
        self.live += 1;
        if let Some(idx) = self.free_slots.pop() {
            let slot = &mut self.slots[idx as usize];
            slot.generation = next_generation(slot.generation);
            slot.bounds = bounds;
            slot.value = Some(value);
            slot.alive = true;
            (idx, slot.generation)
        } else {
            let idx = self.slots.len() as u32;
            self.slots.push(Slot {
                bounds,
                value: Some(value),
                generation: FIRST_GENERATION,
                alive: true,
            });
            (idx, FIRST_GENERATION)
        }
    }
}
