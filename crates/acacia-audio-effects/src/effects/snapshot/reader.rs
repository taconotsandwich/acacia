use std::marker::PhantomData;

use serde::de::DeserializeOwned;

use super::{AudioEffectKind, AudioProcessorSnapshotError};

pub struct Reader<'a> {
    remaining: &'a [u8],
}

pub struct Sequence<'a, T> {
    bytes: &'a [u8],
    count: usize,
    value: PhantomData<T>,
}

impl<'a> Reader<'a> {
    pub fn from_bytes(input: &'a [u8]) -> Self {
        Self { remaining: input }
    }

    pub fn remaining(&self) -> &'a [u8] {
        self.remaining
    }

    pub(crate) fn new(kind: AudioEffectKind, input: &'a [u8]) -> Result<Self, AudioProcessorSnapshotError> {
        Self::with_header(kind as u8, input)
    }

    pub fn with_header<T: serde::Deserialize<'a> + PartialEq>(
        header: T,
        input: &'a [u8],
    ) -> Result<Self, AudioProcessorSnapshotError> {
        let mut reader = Self::from_bytes(input);
        if reader.read::<T>()? != header {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        Ok(reader)
    }

    pub fn read<T: serde::Deserialize<'a>>(&mut self) -> Result<T, AudioProcessorSnapshotError> {
        let (value, remaining) =
            postcard::take_from_bytes(self.remaining).map_err(|_| AudioProcessorSnapshotError::InvalidState)?;
        self.remaining = remaining;
        Ok(value)
    }

    pub fn samples(&mut self, expected: usize) -> Result<Sequence<'a, f32>, AudioProcessorSnapshotError> {
        self.sequence(expected, |_, value: f32| value.is_finite())
    }

    pub fn sequence<T: DeserializeOwned>(
        &mut self,
        expected: usize,
        validate: impl FnMut(usize, T) -> bool,
    ) -> Result<Sequence<'a, T>, AudioProcessorSnapshotError> {
        if self.read::<usize>()? != expected {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.sequence_values(expected, validate)
    }

    pub fn bounded_sequence<T: DeserializeOwned>(
        &mut self,
        maximum: usize,
        validate: impl FnMut(usize, T) -> bool,
    ) -> Result<Sequence<'a, T>, AudioProcessorSnapshotError> {
        let count = self.read::<usize>()?;
        if count > maximum {
            return Err(AudioProcessorSnapshotError::InvalidState);
        }
        self.sequence_values(count, validate)
    }

    fn sequence_values<T: DeserializeOwned>(
        &mut self,
        count: usize,
        mut validate: impl FnMut(usize, T) -> bool,
    ) -> Result<Sequence<'a, T>, AudioProcessorSnapshotError> {
        let start = self.remaining;
        for index in 0..count {
            if !validate(index, self.read()?) {
                return Err(AudioProcessorSnapshotError::InvalidState);
            }
        }
        Ok(Sequence {
            bytes: &start[..start.len() - self.remaining.len()],
            count,
            value: PhantomData,
        })
    }

    pub fn finish(self) -> Result<(), AudioProcessorSnapshotError> {
        if self.remaining.is_empty() {
            Ok(())
        } else {
            Err(AudioProcessorSnapshotError::InvalidState)
        }
    }
}

impl<T: DeserializeOwned> Sequence<'_, T> {
    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    pub fn len(&self) -> usize {
        self.count
    }

    pub fn iter(&self) -> impl ExactSizeIterator<Item = T> + '_ {
        let mut remaining = self.bytes;
        (0..self.count).map(move |_| {
            let (value, rest) =
                postcard::take_from_bytes(remaining).expect("sequence bytes were validated before inspecting history");
            remaining = rest;
            value
        })
    }

    pub fn copy_to(self, destination: &mut [T]) {
        assert_eq!(destination.len(), self.count, "validated count matches destination");
        let mut remaining = self.bytes;
        for value in destination {
            let (next, rest) =
                postcard::take_from_bytes(remaining).expect("sequence bytes were validated before restoring history");
            *value = next;
            remaining = rest;
        }
        assert!(remaining.is_empty(), "validated count matches destination");
    }
}

#[cfg(test)]
#[path = "../../tests/effects/snapshot_reader.rs"]
mod tests;
