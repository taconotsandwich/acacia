use acacia_rhi::Handle;

use crate::error::GpuError;

struct SlotEntry<T> {
    generation: u32,
    value: Option<T>,
}

/// Generational slot map for GPU resource storage. Not public -- used internally
/// by resource stores.
///
/// `T` is the stored value type (e.g. `wgpu::Buffer`). Handles returned are
/// `Handle<T>` with the same `T`.
///
/// Generation starts at 1; generation 0 is reserved for invalid/placeholder handles.
pub(crate) struct SlotMap<T> {
    entries: Vec<SlotEntry<T>>,
    free_list: Vec<u32>,
    kind: &'static str,
}

impl<T> SlotMap<T> {
    pub fn new(kind: &'static str) -> Self {
        Self {
            entries: Vec::new(),
            free_list: Vec::new(),
            kind,
        }
    }

    pub fn insert(&mut self, value: T) -> Handle<T> {
        if let Some(index) = self.free_list.pop() {
            let entry = &mut self.entries[index as usize];
            entry.value = Some(value);
            Handle::from_parts(index, entry.generation).expect("slot map handle generation must be non-zero")
        } else {
            let index = u32::try_from(self.entries.len()).expect("slot map capacity exceeds u32::MAX");
            self.entries.push(SlotEntry {
                generation: 1,
                value: Some(value),
            });
            Handle::from_parts(index, 1).expect("slot map initial handle must be valid")
        }
    }

    pub fn get(&self, handle: Handle<T>) -> Result<&T, GpuError> {
        let index = handle.index() as usize;
        let entry = self.entries.get(index).ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: 0,
        })?;
        if entry.generation != handle.generation() {
            return Err(GpuError::InvalidHandle {
                kind: self.kind,
                index: handle.index(),
                expected: handle.generation(),
                actual: entry.generation,
            });
        }
        entry.value.as_ref().ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: entry.generation,
        })
    }

    pub fn get_mut(&mut self, handle: Handle<T>) -> Result<&mut T, GpuError> {
        let index = handle.index() as usize;
        let entry = self.entries.get_mut(index).ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: 0,
        })?;
        if entry.generation != handle.generation() {
            return Err(GpuError::InvalidHandle {
                kind: self.kind,
                index: handle.index(),
                expected: handle.generation(),
                actual: entry.generation,
            });
        }
        entry.value.as_mut().ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: entry.generation,
        })
    }

    pub fn remove(&mut self, handle: Handle<T>) -> Result<T, GpuError> {
        let index = handle.index() as usize;
        let entry = self.entries.get_mut(index).ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: 0,
        })?;
        if entry.generation != handle.generation() {
            return Err(GpuError::InvalidHandle {
                kind: self.kind,
                index: handle.index(),
                expected: handle.generation(),
                actual: entry.generation,
            });
        }
        let value = entry.value.take().ok_or(GpuError::InvalidHandle {
            kind: self.kind,
            index: handle.index(),
            expected: handle.generation(),
            actual: entry.generation,
        })?;
        entry.generation = entry.generation.wrapping_add(1).max(1);
        self.free_list.push(handle.index());
        Ok(value)
    }

    #[allow(dead_code)]
    pub fn len(&self) -> usize {
        self.entries.iter().filter(|e| e.value.is_some()).count()
    }
}

#[cfg(test)]
#[path = "tests/slot_map/mod.rs"]
mod tests;
