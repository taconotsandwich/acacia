use std::marker::PhantomData;

use serde::de::DeserializeOwned;

use super::{DspEffectKind, DspSnapshotError};

pub(crate) struct Reader<'a> {
    remaining: &'a [u8],
}

pub(crate) struct Sequence<'a, T> {
    bytes: &'a [u8],
    count: usize,
    value: PhantomData<T>,
}

impl<'a> Reader<'a> {
    pub(crate) fn from_bytes(input: &'a [u8]) -> Self {
        Self { remaining: input }
    }

    pub(crate) fn remaining(&self) -> &'a [u8] {
        self.remaining
    }

    pub(crate) fn new(kind: DspEffectKind, input: &'a [u8]) -> Result<Self, DspSnapshotError> {
        Self::with_header(kind as u8, input)
    }

    pub(crate) fn with_header<T: serde::Deserialize<'a> + PartialEq>(
        header: T,
        input: &'a [u8],
    ) -> Result<Self, DspSnapshotError> {
        let mut reader = Self::from_bytes(input);
        if reader.read::<T>()? != header {
            return Err(DspSnapshotError::InvalidState);
        }
        Ok(reader)
    }

    pub(crate) fn read<T: serde::Deserialize<'a>>(&mut self) -> Result<T, DspSnapshotError> {
        let (value, remaining) = postcard::take_from_bytes(self.remaining)
            .map_err(|_| DspSnapshotError::InvalidState)?;
        self.remaining = remaining;
        Ok(value)
    }

    pub(crate) fn samples(
        &mut self,
        expected: usize,
    ) -> Result<Sequence<'a, f32>, DspSnapshotError> {
        self.sequence(expected, |_, value: f32| value.is_finite())
    }

    pub(crate) fn sequence<T: DeserializeOwned>(
        &mut self,
        expected: usize,
        validate: impl FnMut(usize, T) -> bool,
    ) -> Result<Sequence<'a, T>, DspSnapshotError> {
        if self.read::<usize>()? != expected {
            return Err(DspSnapshotError::InvalidState);
        }
        self.sequence_values(expected, validate)
    }

    pub(crate) fn bounded_sequence<T: DeserializeOwned>(
        &mut self,
        maximum: usize,
        validate: impl FnMut(usize, T) -> bool,
    ) -> Result<Sequence<'a, T>, DspSnapshotError> {
        let count = self.read::<usize>()?;
        if count > maximum {
            return Err(DspSnapshotError::InvalidState);
        }
        self.sequence_values(count, validate)
    }

    fn sequence_values<T: DeserializeOwned>(
        &mut self,
        count: usize,
        mut validate: impl FnMut(usize, T) -> bool,
    ) -> Result<Sequence<'a, T>, DspSnapshotError> {
        let start = self.remaining;
        for index in 0..count {
            if !validate(index, self.read()?) {
                return Err(DspSnapshotError::InvalidState);
            }
        }
        Ok(Sequence {
            bytes: &start[..start.len() - self.remaining.len()],
            count,
            value: PhantomData,
        })
    }

    pub(crate) fn finish(self) -> Result<(), DspSnapshotError> {
        if self.remaining.is_empty() {
            Ok(())
        } else {
            Err(DspSnapshotError::InvalidState)
        }
    }
}

impl<T: DeserializeOwned> Sequence<'_, T> {
    pub(crate) fn len(&self) -> usize {
        self.count
    }

    pub(crate) fn iter(&self) -> impl ExactSizeIterator<Item = T> + '_ {
        let mut remaining = self.bytes;
        (0..self.count).map(move |_| {
            let (value, rest) = postcard::take_from_bytes(remaining)
                .expect("sequence bytes were validated before inspecting history");
            remaining = rest;
            value
        })
    }

    pub(crate) fn copy_to(self, destination: &mut [T]) {
        assert_eq!(
            destination.len(),
            self.count,
            "validated count matches destination"
        );
        let mut remaining = self.bytes;
        for value in destination {
            let (next, rest) = postcard::take_from_bytes(remaining)
                .expect("sequence bytes were validated before restoring history");
            *value = next;
            remaining = rest;
        }
        assert!(remaining.is_empty(), "validated count matches destination");
    }
}
