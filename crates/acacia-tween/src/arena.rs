use crate::id::SlotId;

struct Slot {
    generation: u32,
    dense: Option<u32>,
}

/// Dense live data with stable generational identities. No slot-capacity scan
/// and no allocation on insertion/removal after construction.
pub(crate) struct Arena<T> {
    slots: Vec<Slot>,
    data: Vec<T>,
    ids: Vec<SlotId>,
    free: Vec<u32>,
}

impl<T> Arena<T> {
    pub fn next_id(&self) -> Option<SlotId> {
        let index = *self.free.last()?;
        Some(SlotId {
            index,
            generation: self.slots[index as usize].generation,
        })
    }
    pub fn new(capacity: u32) -> Self {
        Self {
            slots: (0..capacity)
                .map(|_| Slot {
                    generation: 0,
                    dense: None,
                })
                .collect(),
            data: Vec::with_capacity(capacity as usize),
            ids: Vec::with_capacity(capacity as usize),
            free: (0..capacity).rev().collect(),
        }
    }

    #[inline(always)]
    pub fn insert(&mut self, value: T) -> Option<SlotId> {
        let index = self.free.pop()?;
        let slot = &mut self.slots[index as usize];
        let id = SlotId {
            index,
            generation: slot.generation,
        };
        slot.dense = Some(self.data.len() as u32);
        self.data.push(value);
        self.ids.push(id);
        Some(id)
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
        let value = self.data.swap_remove(dense);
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
        self.data.len()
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
mod tests {
    use super::*;

    #[test]
    fn moved_entries_keep_their_handles_and_recycled_handles_stay_stale() {
        let mut arena = Arena::new(4);
        let a = arena.insert(10).unwrap();
        let b = arena.insert(20).unwrap();
        let c = arena.insert(30).unwrap();
        assert_eq!(arena.remove(b), Some(20));
        assert_eq!(arena.get(c), Some(&30));
        *arena.get_mut(c).unwrap() = 31;
        let replacement = arena.insert(40).unwrap();
        assert_eq!(replacement.index, b.index);
        assert_ne!(replacement.generation, b.generation);
        assert!(arena.get(b).is_none());
        assert_eq!(arena.remove(a), Some(10));
        assert_eq!(arena.get(replacement), Some(&40));
        assert_eq!(arena.get(c), Some(&31));
    }

    #[test]
    fn sparse_occupancy_iterates_only_dense_live_data() {
        let mut arena = Arena::new(65_536);
        arena.insert(1);
        assert_eq!(arena.iter_mut().len(), 1);
        assert_eq!(arena.len(), 1);
    }
}
