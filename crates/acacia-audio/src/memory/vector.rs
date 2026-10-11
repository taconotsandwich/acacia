use super::{AudioMemory, AudioMemoryCategory, MemoryReservation};
use crate::AudioError;
use std::ops::{Deref, DerefMut};

pub(crate) struct DspVec<T> {
    values: Vec<T>,
    storage: Option<MemoryReservation>,
    retain_empty_capacity: bool,
}

pub(crate) struct Insertion<'a, T> {
    target: &'a mut DspVec<T>,
    growth: Growth<T>,
    index: usize,
    count: usize,
}

pub(crate) struct Growth<T> {
    replacement: Option<(Vec<T>, MemoryReservation)>,
    old_capacity: usize,
}

impl<T> Default for DspVec<T> {
    fn default() -> Self {
        Self {
            values: Vec::new(),
            storage: None,
            retain_empty_capacity: false,
        }
    }
}

impl<T> DspVec<T> {
    pub(crate) fn retaining_capacity() -> Self {
        Self {
            retain_empty_capacity: true,
            ..Self::default()
        }
    }

    pub(crate) fn prepare_insert(
        &mut self,
        index: usize,
        count: usize,
        memory: &AudioMemory,
    ) -> Result<Insertion<'_, T>, AudioError> {
        assert!(index <= self.values.len());
        let growth = self.prepare_growth(count, memory)?;
        Ok(Insertion {
            target: self,
            growth,
            index,
            count,
        })
    }

    pub(crate) fn prepare_growth(
        &self,
        count: usize,
        memory: &AudioMemory,
    ) -> Result<Growth<T>, AudioError> {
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
        Ok(Growth {
            replacement,
            old_capacity: self.values.capacity(),
        })
    }

    pub(crate) fn commit_growth(&mut self, growth: Growth<T>) {
        assert_eq!(self.values.capacity(), growth.old_capacity);
        if let Some((mut replacement, storage)) = growth.replacement {
            assert!(replacement.capacity() >= self.values.len());
            replacement.append(&mut self.values);
            self.values = replacement;
            self.storage = Some(storage);
        }
    }

    pub(crate) fn insert_reserved(&mut self, index: usize, value: T) {
        assert!(self.values.len() < self.values.capacity());
        self.values.insert(index, value);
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
        if self.values.is_empty() && !self.retain_empty_capacity {
            self.values = Vec::new();
            self.storage = None;
        }
    }
}

impl<T> Insertion<'_, T> {
    pub(crate) fn commit(self, values: impl ExactSizeIterator<Item = T>) {
        assert_eq!(values.len(), self.count);
        self.target.commit_growth(self.growth);
        for (offset, value) in values.enumerate() {
            self.target.insert_reserved(self.index + offset, value);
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
