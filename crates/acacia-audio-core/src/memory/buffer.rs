use crate::memory::AudioMemoryInternal;
use std::ops::{Deref, DerefMut};

use super::{AudioMemory, AudioMemoryCategory, MemoryReservation};
use crate::AudioError;

#[derive(Debug)]
pub struct DspBuffer<T> {
    values: Box<[T]>,
    _storage: Option<MemoryReservation>,
}

impl<T: PartialEq> PartialEq for DspBuffer<T> {
    fn eq(&self, other: &Self) -> bool {
        self.values == other.values
    }
}

impl<T> Default for DspBuffer<T> {
    fn default() -> Self {
        Self {
            values: Box::default(),
            _storage: None,
        }
    }
}

impl<T> DspBuffer<T> {
    pub fn try_from_fn(
        count: usize,
        memory: &AudioMemory,
        mut build: impl FnMut(usize) -> Result<T, AudioError>,
    ) -> Result<Self, AudioError> {
        let bytes = count
            .checked_mul(size_of::<T>())
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(AudioError::InvalidParameter {
                name: "DSP buffer",
                reason: "capacity exceeds the addressable range",
            })?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        let mut values = Vec::with_capacity(count);
        for index in 0..count {
            values.push(build(index)?);
        }
        Ok(Self {
            values: values.into_boxed_slice(),
            _storage: Some(storage),
        })
    }
}

impl<T: Clone> DspBuffer<T> {
    pub fn filled(count: usize, value: T, memory: &AudioMemory) -> Result<Self, AudioError> {
        Self::try_from_fn(count, memory, |_| Ok(value.clone()))
    }

    pub fn copy_from(values: &[T], memory: &AudioMemory) -> Result<Self, AudioError> {
        Self::try_from_fn(values.len(), memory, |index| Ok(values[index].clone()))
    }
}

impl<T> Deref for DspBuffer<T> {
    type Target = [T];
    fn deref(&self) -> &[T] {
        &self.values
    }
}

impl<T> DerefMut for DspBuffer<T> {
    fn deref_mut(&mut self) -> &mut [T] {
        &mut self.values
    }
}

impl<'a, T> IntoIterator for &'a DspBuffer<T> {
    type Item = &'a T;
    type IntoIter = std::slice::Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.iter()
    }
}

impl<'a, T> IntoIterator for &'a mut DspBuffer<T> {
    type Item = &'a mut T;
    type IntoIter = std::slice::IterMut<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.values.iter_mut()
    }
}
