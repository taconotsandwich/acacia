//! Generational `(index, generation)` slot storage for `no_std` + `alloc`.

use alloc::vec::Vec;

#[derive(Debug)]
struct Slot<T> {
    generation: u32,
    value: Option<T>,
}

/// Dense vector-backed slot table with non-zero generations and saturating slot
/// retirement.
///
/// Generations start at `1`; generation `0` is never emitted so callers can
/// treat `0` as an invalid/null generation. Removing an entry increments its
/// slot generation unless it has already reached `u32::MAX`, in which case the
/// slot is retired permanently instead of wrapping and recycling stale handles.
#[derive(Debug)]
pub struct SlotTable<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
}

impl<T> SlotTable<T> {
    /// Construct an empty slot table.
    #[must_use]
    pub const fn new() -> Self {
        Self {
            slots: Vec::new(),
            free: Vec::new(),
        }
    }

    /// Store `value` and return its `(index, generation)` key, or `None` if all
    /// `u32` slot indices are exhausted.
    pub fn insert(&mut self, value: T) -> Option<(u32, u32)> {
        if let Some(index) = self.free.pop() {
            let slot = &mut self.slots[index as usize];
            slot.value = Some(value);
            return Some((index, slot.generation));
        }

        let index = u32::try_from(self.slots.len()).ok()?;
        self.slots.push(Slot {
            generation: 1,
            value: Some(value),
        });
        Some((index, 1))
    }

    /// Borrow a live value by `(index, generation)`.
    ///
    /// On failure, returns the slot's current generation (`0` when `index` is out
    /// of bounds).
    pub fn get(&self, index: u32, generation: u32) -> Result<&T, u32> {
        let slot = self.slots.get(index as usize).ok_or(0u32)?;
        if slot.generation != generation {
            return Err(slot.generation);
        }
        slot.value.as_ref().ok_or(slot.generation)
    }

    /// Mutably borrow a live value by `(index, generation)`.
    ///
    /// On failure, returns the slot's current generation (`0` when `index` is out
    /// of bounds).
    pub fn get_mut(&mut self, index: u32, generation: u32) -> Result<&mut T, u32> {
        let slot = self.slots.get_mut(index as usize).ok_or(0u32)?;
        if slot.generation != generation {
            return Err(slot.generation);
        }
        slot.value.as_mut().ok_or(slot.generation)
    }

    /// Remove and return a live value by `(index, generation)`.
    ///
    /// On failure, returns the slot's current generation (`0` when `index` is out
    /// of bounds).
    pub fn remove(&mut self, index: u32, generation: u32) -> Result<T, u32> {
        let slot = self.slots.get_mut(index as usize).ok_or(0u32)?;
        if slot.generation != generation {
            return Err(slot.generation);
        }
        let value = slot.value.take().ok_or(slot.generation)?;
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(index);
        }
        Ok(value)
    }

    /// Count currently occupied slots.
    #[must_use]
    pub fn len(&self) -> usize {
        self.slots.iter().filter(|slot| slot.value.is_some()).count()
    }

    /// Return `true` when no slots are currently occupied.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.slots.iter().all(|slot| slot.value.is_none())
    }
}

impl<T> Default for SlotTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[path = "tests/slot_map.rs"]
mod tests;
