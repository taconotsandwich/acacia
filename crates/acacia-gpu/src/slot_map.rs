use acacia_core::SlotTable;
use acacia_rhi::Handle;

use crate::error::GpuError;

/// Generational slot map for GPU resource storage. Not public -- used internally
/// by resource stores.
///
/// `T` is the stored value type (e.g. `wgpu::Buffer`). Handles returned are
/// `Handle<T>` with the same `T`.
///
/// Generation starts at 1; generation 0 is reserved for invalid/placeholder handles.
pub(crate) struct SlotMap<T> {
    slots: SlotTable<T>,
    kind: &'static str,
}

impl<T> SlotMap<T> {
    pub fn new(kind: &'static str) -> Self {
        Self {
            slots: SlotTable::new(),
            kind,
        }
    }

    pub fn with_generation_range(kind: &'static str, initial_generation: u32, max_generation: u32) -> Self {
        Self {
            slots: SlotTable::with_generation_range(initial_generation, max_generation),
            kind,
        }
    }

    pub fn insert(&mut self, value: T) -> Handle<T> {
        let (index, generation) = self.slots.insert(value).expect("slot map capacity exceeds u32::MAX");
        Handle::from_parts(index, generation).expect("slot map handle generation must be non-zero")
    }

    pub fn get(&self, handle: Handle<T>) -> Result<&T, GpuError> {
        self.slots
            .get(handle.index(), handle.generation())
            .map_err(|actual| self.invalid_handle(handle, actual))
    }

    pub fn get_mut(&mut self, handle: Handle<T>) -> Result<&mut T, GpuError> {
        let kind = self.kind;
        self.slots
            .get_mut(handle.index(), handle.generation())
            .map_err(|actual| GpuError::InvalidHandle {
                kind,
                index: handle.index(),
                expected: handle.generation(),
                actual,
            })
    }

    pub fn remove(&mut self, handle: Handle<T>) -> Result<T, GpuError> {
        self.slots
            .remove(handle.index(), handle.generation())
            .map_err(|actual| self.invalid_handle(handle, actual))
    }

    /// Every live value with its handle, in slot order.
    #[cfg(feature = "compute")]
    pub fn iter(&self) -> impl Iterator<Item = (Handle<T>, &T)> {
        self.slots
            .iter()
            .filter_map(|(index, generation, value)| Some((Handle::from_parts(index, generation)?, value)))
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.slots.len()
    }

    fn invalid_handle(&self, handle: Handle<T>, actual: u32) -> GpuError {
        GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual,
        }
    }
}

#[cfg(test)]
#[path = "tests/slot_map/mod.rs"]
mod tests;
