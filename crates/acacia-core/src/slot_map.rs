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
/// Generations start at `initial_generation` (`1` by default); generation `0`
/// is never emitted so callers can treat `0` as an invalid/null generation.
/// Removing an entry increments its slot generation unless it has already
/// reached `max_generation` (`u32::MAX` by default), in which case the slot is
/// retired permanently instead of wrapping or crossing into another generation
/// range.
#[derive(Debug)]
pub struct SlotTable<T> {
    slots: Vec<Slot<T>>,
    free: Vec<u32>,
    initial_generation: u32,
    max_generation: u32,
}

impl<T> SlotTable<T> {
    /// Construct an empty slot table with generations in `1..=u32::MAX`.
    #[must_use]
    pub const fn new() -> Self {
        Self::with_generation_range(1, u32::MAX)
    }

    /// Construct an empty slot table whose generations start at
    /// `initial_generation` and retire after `max_generation`.
    ///
    /// # Panics
    ///
    /// Panics if `initial_generation == 0` or `max_generation < initial_generation`.
    #[must_use]
    pub const fn with_generation_range(initial_generation: u32, max_generation: u32) -> Self {
        assert!(
            initial_generation >= 1,
            "slot table initial generation must be non-zero"
        );
        assert!(
            max_generation >= initial_generation,
            "slot table max generation must be at least initial generation"
        );
        Self {
            slots: Vec::new(),
            free: Vec::new(),
            initial_generation,
            max_generation,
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
        let generation = self.initial_generation;
        self.slots.push(Slot {
            generation,
            value: Some(value),
        });
        Some((index, generation))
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
        if slot.generation < self.max_generation {
            slot.generation += 1;
            self.free.push(index);
        }
        Ok(value)
    }

    /// Every live value with its index and generation, in slot order.
    pub fn iter(&self) -> impl Iterator<Item = (u32, u32, &T)> {
        (0u32..)
            .zip(&self.slots)
            .filter_map(|(index, slot)| Some((index, slot.generation, slot.value.as_ref()?)))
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
