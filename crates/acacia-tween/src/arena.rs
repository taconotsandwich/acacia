use crate::id::SlotId;

struct Slot {
    generation: u32,
    dense: Option<u32>,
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
    pub fn new(capacity: u32) -> Self {
        Self {
            slots: (0..capacity)
                .map(|_| Slot {
                    generation: 0,
                    dense: None,
                })
                .collect(),
            data: (0..capacity).map(|_| T::empty()).collect(),
            ids: Vec::with_capacity(capacity as usize),
            free: (0..capacity).rev().collect(),
        }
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
mod tests {
    use super::*;

    impl Vacant for i32 {
        fn empty() -> Self {
            0
        }
    }

    fn insert(arena: &mut Arena<i32>, value: i32) -> SlotId {
        let (id, slot) = arena.emplace().unwrap();
        *slot = value;
        id
    }

    #[test]
    fn moved_entries_keep_their_handles_and_recycled_handles_stay_stale() {
        let mut arena = Arena::new(4);
        let a = insert(&mut arena, 10);
        let b = insert(&mut arena, 20);
        let c = insert(&mut arena, 30);
        assert_eq!(arena.remove(b), Some(20));
        assert_eq!(arena.get(c), Some(&30));
        *arena.get_mut(c).unwrap() = 31;
        let replacement = insert(&mut arena, 40);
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
        insert(&mut arena, 1);
        assert_eq!(arena.iter_mut().len(), 1);
        assert_eq!(arena.len(), 1);
    }
}
