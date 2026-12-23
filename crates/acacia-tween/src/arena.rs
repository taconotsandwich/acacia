use crate::{TweenError, capacity::reserved, id::SlotId};

struct Slot {
    generation: u32,
    dense: Option<u32>,
    /// Held for a value that arrives later through [`Arena::fill`].
    reserved: bool,
}

/// What an arena slot holds while nothing lives in it.
pub(crate) trait Vacant {
    fn empty() -> Self;
}

/// Dense live data with stable generational identities. No slot-capacity scan
/// and no allocation on insertion/removal after construction. Every slot is
/// provisioned up front, so a first use faults no pages and a caller can build a
/// value where it stays, instead of on the stack and copied in by a `push`.
pub(crate) struct Arena<T> {
    slots: Vec<Slot>,
    /// Live values first, then one vacant value per unused slot.
    data: Vec<T>,
    ids: Vec<SlotId>,
    free: Vec<u32>,
}

impl<T: Vacant> Arena<T> {
    /// Reserves every buffer before filling any, so a refused reservation
    /// fails with [`TweenError::Allocation`] before a page is touched.
    pub fn new(capacity: u32) -> Result<Self, TweenError> {
        let count = capacity as usize;
        let mut slots = reserved(count)?;
        let mut data = reserved(count)?;
        let ids = reserved(count)?;
        let mut free = reserved(count)?;
        slots.extend((0..capacity).map(|_| Slot {
            generation: 0,
            dense: None,
            reserved: false,
        }));
        data.extend((0..capacity).map(|_| T::empty()));
        free.extend((0..capacity).rev());
        Ok(Self { slots, data, ids, free })
    }

    /// Takes a slot and returns its vacant value for the caller to overwrite.
    #[inline(always)]
    pub fn emplace(&mut self) -> Option<(SlotId, &mut T)> {
        let index = self.free.pop()?;
        let slot = &mut self.slots[index as usize];
        let id = SlotId {
            index,
            generation: slot.generation,
        };
        let dense = self.ids.len();
        slot.dense = Some(dense as u32);
        self.ids.push(id);
        Some((id, &mut self.data[dense]))
    }

    /// Takes a slot whose value arrives later, so its identity can be handed out
    /// first. The slot holds nothing until [`fill`](Self::fill) and is not free
    /// again until [`release`](Self::release).
    pub fn reserve(&mut self) -> Option<SlotId> {
        let index = self.free.pop()?;
        let slot = &mut self.slots[index as usize];
        slot.reserved = true;
        Some(SlotId {
            index,
            generation: slot.generation,
        })
    }

    /// Makes a reserved slot live and returns its vacant value to overwrite.
    #[inline(always)]
    pub fn fill(&mut self, id: SlotId) -> Option<&mut T> {
        let slot = self.slots.get_mut(id.index as usize)?;
        if !slot.reserved || slot.generation != id.generation {
            return None;
        }
        slot.reserved = false;
        let dense = self.ids.len();
        slot.dense = Some(dense as u32);
        self.ids.push(id);
        Some(&mut self.data[dense])
    }

    /// Frees a reserved slot that was never filled. Its identity goes stale.
    pub fn release(&mut self, id: SlotId) -> bool {
        let Some(slot) = self.slots.get_mut(id.index as usize) else {
            return false;
        };
        if !slot.reserved || slot.generation != id.generation {
            return false;
        }
        slot.reserved = false;
        if let Some(generation) = slot.generation.checked_add(1) {
            slot.generation = generation;
            self.free.push(id.index);
        }
        true
    }

    /// Whether `id` names a slot reserved and not yet filled.
    pub fn is_reserved(&self, id: SlotId) -> bool {
        self.slots
            .get(id.index as usize)
            .is_some_and(|slot| slot.reserved && slot.generation == id.generation)
    }

    #[inline(always)]
    fn dense_index(&self, id: SlotId) -> Option<usize> {
        let slot = self.slots.get(id.index as usize)?;
        if slot.generation != id.generation {
            return None;
        }
        slot.dense.map(|index| index as usize)
    }

    #[inline(always)]
    pub fn get(&self, id: SlotId) -> Option<&T> {
        self.data.get(self.dense_index(id)?)
    }

    #[inline(always)]
    pub fn get_mut(&mut self, id: SlotId) -> Option<&mut T> {
        let dense = self.dense_index(id)?;
        self.data.get_mut(dense)
    }

    pub fn remove(&mut self, id: SlotId) -> Option<T> {
        let dense = self.dense_index(id)?;
        let last = self.ids.len() - 1;
        self.data.swap(dense, last);
        let value = core::mem::replace(&mut self.data[last], T::empty());
        self.ids.swap_remove(dense);
        if let Some(moved) = self.ids.get(dense) {
            self.slots[moved.index as usize].dense = Some(dense as u32);
        }
        let slot = &mut self.slots[id.index as usize];
        slot.dense = None;
        // A saturated generation retires its slot instead of reviving old IDs.
        if let Some(generation) = slot.generation.checked_add(1) {
            slot.generation = generation;
            self.free.push(id.index);
        }
        Some(value)
    }

    pub fn len(&self) -> usize {
        self.ids.len()
    }
    pub fn capacity(&self) -> usize {
        self.slots.len()
    }
    pub fn has_space(&self) -> bool {
        !self.free.is_empty()
    }
    pub fn ids(&self) -> &[SlotId] {
        &self.ids
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = (SlotId, &T)> {
        self.ids.iter().copied().zip(self.data.iter())
    }

    pub fn iter_mut(&mut self) -> impl ExactSizeIterator<Item = (SlotId, &mut T)> {
        self.ids.iter().copied().zip(self.data.iter_mut())
    }
}

#[cfg(test)]
#[path = "tests/arena.rs"]
mod tests;
