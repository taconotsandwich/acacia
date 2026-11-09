//! Generational `u64` ids for objects an export hands to the managed host.

use alloc::vec::Vec;

/// Owns the objects behind a set of `u64` export ids.
///
/// An id packs a slot index in its low 32 bits and the slot's generation in
/// its high 32 bits. Generations start at 1, so `0` is never a live id.
/// Removing an object bumps its slot's generation, so the old id, a second
/// remove, or an id with a made-up generation finds nothing. A slot whose
/// generation reaches `u32::MAX` is retired instead of reused, so an id is
/// never issued twice.
#[derive(Debug)]
pub struct HandleTable<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

#[derive(Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

impl<T> HandleTable<T> {
    /// An empty table, usable in a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    /// Stores `value` and returns its id, or `None` when every slot index is
    /// taken.
    pub fn insert(&mut self, value: T) -> Option<u64> {
        let index = match self.free.pop() {
            Some(index) => index,
            None => {
                let index = u32::try_from(self.slots.len()).ok()?;
                self.slots.push(Slot {
                    generation: 1,
                    value: None,
                });
                index
            }
        };
        let slot = &mut self.slots[index as usize];
        slot.value = Some(value);
        Some(pack(index, slot.generation))
    }

    /// The object behind `id`, or `None` when `id` is not live.
    #[must_use]
    pub fn get(&self, id: u64) -> Option<&T> {
        let (index, generation) = unpack(id);
        let slot = self.slots.get(index as usize)?;
        if slot.generation == generation {
            slot.value.as_ref()
        } else {
            None
        }
    }

    /// The object behind `id` for writing, or `None` when `id` is not live.
    pub fn get_mut(&mut self, id: u64) -> Option<&mut T> {
        let (index, generation) = unpack(id);
        let slot = self.slots.get_mut(index as usize)?;
        if slot.generation == generation {
            slot.value.as_mut()
        } else {
            None
        }
    }

    /// Takes the object behind `id` out of the table, or returns `None` when
    /// `id` is not live. Every id for the slot is stale afterwards.
    pub fn remove(&mut self, id: u64) -> Option<T> {
        let (index, generation) = unpack(id);
        let slot = self.slots.get_mut(index as usize)?;
        if slot.generation != generation {
            return None;
        }
        let value = slot.value.take()?;
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(index);
        }
        Some(value)
    }
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

const fn pack(index: u32, generation: u32) -> u64 {
    ((generation as u64) << 32) | index as u64
}

const fn unpack(id: u64) -> (u32, u32) {
    // Truncation is the point: the low half is the index, the high half the
    // generation.
    (id as u32, (id >> 32) as u32)
}

#[cfg(test)]
#[path = "tests/handle.rs"]
mod tests;
