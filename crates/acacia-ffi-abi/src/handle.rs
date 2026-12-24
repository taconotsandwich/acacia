//! Generational `u64` ids for objects an export hands to the managed host.

use alloc::vec::Vec;
#[cfg(feature = "std")]
use std::sync::{Mutex, MutexGuard, PoisonError};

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
    live: usize,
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
            live: 0,
        }
    }

    /// Number of live objects currently stored in the table.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.live
    }

    /// Returns `true` when no live objects are stored in the table.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.live == 0
    }

    /// Iterates over references to all live objects in slot order.
    pub fn values(&self) -> impl Iterator<Item = &T> {
        self.slots.iter().filter_map(|slot| slot.value.as_ref())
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
                // The free list has room for every slot, so a removal takes
                // no memory: it runs where an owner drops, in a frame too.
                self.free.reserve(self.slots.len());
                index
            }
        };
        let slot = &mut self.slots[index as usize];
        slot.value = Some(value);
        self.live += 1;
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
    /// Never allocates.
    pub fn remove(&mut self, id: u64) -> Option<T> {
        let (index, generation) = unpack(id);
        let slot = self.slots.get_mut(index as usize)?;
        if slot.generation != generation {
            return None;
        }
        let value = slot.value.take()?;
        self.live -= 1;
        if let Some(next) = slot.generation.checked_add(1) {
            slot.generation = next;
            self.free.push(index);
        }
        Some(value)
    }

    /// Retains only live entries for which `keep` returns `true`, retiring
    /// removed slots' generations just like [`Self::remove`].
    pub fn retain(&mut self, mut keep: impl FnMut(&mut T) -> bool) {
        for (index, slot) in self.slots.iter_mut().enumerate() {
            let remove = match slot.value.as_mut() {
                Some(value) => !keep(value),
                None => false,
            };
            if remove {
                slot.value = None;
                self.live -= 1;
                if let Some(next) = slot.generation.checked_add(1) {
                    slot.generation = next;
                    self.free.push(index as u32);
                }
            }
        }
    }
}

impl<T> Default for HandleTable<T> {
    fn default() -> Self {
        Self::new()
    }
}

/// Why a checked handle lookup in [`SyncHandleTable`] failed.
#[cfg(feature = "std")]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HandleError {
    /// The caller passed `0` (a null handle).
    Null,
    /// The handle is not live (released, stale generation, or never issued).
    NotLive,
}

/// Mutex-guarded generational `u64` handle table for objects owned across FFI.
///
/// Id `0` is never allocated and any stale or unissued handle fails lookup.
#[cfg(feature = "std")]
#[derive(Debug)]
pub struct SyncHandleTable<T>(Mutex<HandleTable<T>>);

#[cfg(feature = "std")]
impl<T> SyncHandleTable<T> {
    /// Creates an empty table usable inside a `static`.
    #[must_use]
    pub const fn new() -> Self {
        Self(Mutex::new(HandleTable::new()))
    }

    fn lock(&self) -> MutexGuard<'_, HandleTable<T>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// Number of live entries currently in the table.
    #[must_use]
    pub fn len(&self) -> usize {
        self.lock().len()
    }

    /// Returns `true` when no live entries are in the table.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Stores `value` and returns its generational id, or `None` when the table
    /// is full.
    pub fn insert(&self, value: T) -> Option<u64> {
        self.lock().insert(value)
    }

    /// Stores `value` and returns its generational id, or records
    /// `exhaustion_message` as the last error and returns `0`.
    pub fn insert_or_error(&self, value: T, exhaustion_message: &str) -> u64 {
        self.insert(value).unwrap_or_else(|| {
            crate::last_error::set(exhaustion_message);
            0
        })
    }

    /// Clones the live entry behind `id`, or returns `None` when `id` is not
    /// live.
    #[must_use]
    pub fn get_cloned(&self, id: u64) -> Option<T>
    where
        T: Clone,
    {
        self.lock().get(id).cloned()
    }

    /// Removes and returns the entry behind `id`. Non-live ids (including `0`)
    /// return `None`.
    pub fn remove(&self, id: u64) -> Option<T> {
        self.lock().remove(id)
    }

    /// Reads the entry behind `id`, returning `None` if `id` is not live.
    pub fn with<R>(&self, id: u64, f: impl FnOnce(&T) -> R) -> Option<R> {
        self.lock().get(id).map(f)
    }

    /// Mutates the entry behind `id`, returning `None` if `id` is not live.
    pub fn with_mut<R>(&self, id: u64, f: impl FnOnce(&mut T) -> R) -> Option<R> {
        self.lock().get_mut(id).map(f)
    }

    /// Reads the entry behind `id`, recording a diagnostic in the last-error
    /// buffer and returning [`HandleError::Null`] for `0` or
    /// [`HandleError::NotLive`] for any other non-live handle.
    ///
    /// # Errors
    ///
    /// Returns [`HandleError::Null`] when `id == 0`, or [`HandleError::NotLive`]
    /// when `id` does not refer to a live entry.
    pub fn with_checked<R>(&self, id: u64, kind: &str, f: impl FnOnce(&T) -> R) -> Result<R, HandleError> {
        if id == 0 {
            crate::last_error::set(&alloc::format!("null {kind} handle"));
            return Err(HandleError::Null);
        }
        match self.lock().get(id) {
            Some(entry) => Ok(f(entry)),
            None => {
                crate::last_error::set(&alloc::format!("{kind} handle {id} is not live"));
                Err(HandleError::NotLive)
            }
        }
    }

    /// Mutates the entry behind `id`, recording a diagnostic in the last-error
    /// buffer and returning [`HandleError::Null`] for `0` or
    /// [`HandleError::NotLive`] for any other non-live handle.
    ///
    /// # Errors
    ///
    /// Returns [`HandleError::Null`] when `id == 0`, or [`HandleError::NotLive`]
    /// when `id` does not refer to a live entry.
    pub fn with_mut_checked<R>(&self, id: u64, kind: &str, f: impl FnOnce(&mut T) -> R) -> Result<R, HandleError> {
        if id == 0 {
            crate::last_error::set(&alloc::format!("null {kind} handle"));
            return Err(HandleError::Null);
        }
        match self.lock().get_mut(id) {
            Some(entry) => Ok(f(entry)),
            None => {
                crate::last_error::set(&alloc::format!("{kind} handle {id} is not live"));
                Err(HandleError::NotLive)
            }
        }
    }

    /// Runs `f` with a shared borrow of the underlying [`HandleTable`].
    pub fn with_table<R>(&self, f: impl FnOnce(&HandleTable<T>) -> R) -> R {
        f(&self.lock())
    }

    /// Runs `f` with an exclusive borrow of the underlying [`HandleTable`].
    pub fn with_table_mut<R>(&self, f: impl FnOnce(&mut HandleTable<T>) -> R) -> R {
        f(&mut self.lock())
    }
}

#[cfg(feature = "std")]
impl<T> Default for SyncHandleTable<T> {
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
