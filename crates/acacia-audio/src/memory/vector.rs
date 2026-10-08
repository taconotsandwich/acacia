use super::{AudioMemory, AudioMemoryCategory, MemoryReservation};
use crate::AudioError;
use std::ops::{Deref, DerefMut};

pub(crate) struct DspVec<T> {
    values: Vec<T>,
    storage: Option<MemoryReservation>,
}

pub(crate) struct Insertion<'a, T> {
    target: &'a mut DspVec<T>,
    replacement: Option<(Vec<T>, MemoryReservation)>,
    index: usize,
    count: usize,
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
    pub(crate) fn prepare_insert(
        &mut self,
        index: usize,
        count: usize,
        memory: &AudioMemory,
    ) -> Result<Insertion<'_, T>, AudioError> {
        assert!(index <= self.values.len());
        let required = self.values.len().checked_add(count).ok_or_else(too_large)?;
        let replacement = if required > self.values.capacity() {
            let capacity = self
                .values
                .capacity()
                .max(1)
                .checked_mul(2)
                .ok_or_else(too_large)?
                .max(required);
            let bytes = capacity
                .checked_mul(size_of::<T>())
                .filter(|bytes| *bytes <= isize::MAX as usize)
                .ok_or_else(too_large)?;
            let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
            Some((Vec::with_capacity(capacity), storage))
        } else {
            None
        };
        Ok(Insertion {
            target: self,
            replacement,
            index,
            count,
        })
    }

    pub(crate) fn try_insert_with(
        &mut self,
        index: usize,
        memory: &AudioMemory,
        build: impl FnOnce() -> Result<T, AudioError>,
    ) -> Result<(), AudioError> {
        let insertion = self.prepare_insert(index, 1, memory)?;
        let value = build()?;
        insertion.commit(std::iter::once(value));
        Ok(())
    }

    pub(crate) fn remove(&mut self, index: usize) -> T {
        let value = self.values.remove(index);
        self.release_empty();
        value
    }

    pub(crate) fn retain(&mut self, keep: impl FnMut(&mut T) -> bool) {
        self.values.retain_mut(keep);
        self.release_empty();
    }

    fn release_empty(&mut self) {
        if self.values.is_empty() {
            self.values = Vec::new();
            self.storage = None;
        }
    }
}

impl<T> Insertion<'_, T> {
    pub(crate) fn commit(self, values: impl ExactSizeIterator<Item = T>) {
        assert_eq!(values.len(), self.count);
        if let Some((mut replacement, storage)) = self.replacement {
            replacement.append(&mut self.target.values);
            self.target.values = replacement;
            self.target.storage = Some(storage);
        }
        for (offset, value) in values.enumerate() {
            self.target.values.insert(self.index + offset, value);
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
