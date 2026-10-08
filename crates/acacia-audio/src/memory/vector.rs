use super::{AudioMemory, AudioMemoryCategory, MemoryReservation};
use crate::AudioError;
use std::ops::{Deref, DerefMut};

pub(crate) struct DspVec<T> {
    values: Vec<T>,
    storage: Option<MemoryReservation>,
}

impl<T> Default for DspVec<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            storage: None,
        }
    }
}

impl<T> DspVec<T> {
    pub(crate) fn try_insert_with(
        &mut self,
        index: usize,
        memory: &AudioMemory,
        build: impl FnOnce() -> Result<T, AudioError>,
    ) -> Result<(), AudioError> {
        assert!(index <= self.values.len());
        let replacement = if self.values.len() == self.values.capacity() {
            let capacity = self
                .values
                .capacity()
                .max(1)
                .checked_mul(2)
                .ok_or_else(too_large)?;
            let bytes = capacity
                .checked_mul(size_of::<T>())
                .filter(|bytes| *bytes <= isize::MAX as usize)
                .ok_or_else(too_large)?;
            let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
            Some((Vec::with_capacity(capacity), storage))
        } else {
            None
        };
        let value = build()?;
        if let Some((mut values, storage)) = replacement {
            values.append(&mut self.values);
            self.values = values;
            self.storage = Some(storage);
        }
        self.values.insert(index, value);
        Ok(())
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(&mut T) -> bool) {
        self.values.retain_mut(keep);
        if self.values.is_empty() {
            self.values = Vec::new();
            self.storage = None;
        }
    }
}

impl<T> Deref for DspVec<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.values
    }
}

impl<T> DerefMut for DspVec<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.values
    }
}

fn too_large() -> AudioError {
    AudioError::InvalidParameter {
        name: "audio control storage",
        reason: "capacity exceeds the addressable range",
    }
}
