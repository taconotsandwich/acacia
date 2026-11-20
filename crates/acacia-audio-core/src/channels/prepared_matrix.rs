use crate::channels::matrix::ChannelMixMatrixInternal;
use crate::memory::AudioMemoryInternal;
use std::{ops::Deref, sync::Arc};

use crate::{AudioError, AudioMemory, AudioMemoryCategory, ChannelMixMatrix, SpeakerLayout};

#[derive(Debug)]
struct Shared {
    matrix: ChannelMixMatrix,
    _storage: crate::memory::MemoryReservation,
}

/// An admitted immutable matrix shared by control and render owners.
#[derive(Clone, Debug)]
pub struct PreparedMixMatrix(Arc<Shared>);

impl PreparedMixMatrix {
    pub fn new(matrix: ChannelMixMatrix, memory: &AudioMemory) -> Result<Self, AudioError> {
        Self::build(matrix.storage_bytes(), memory, || matrix)
    }

    pub fn copy(matrix: &ChannelMixMatrix, memory: &AudioMemory) -> Result<Self, AudioError> {
        Self::build(std::mem::size_of_val(matrix.gains()), memory, || {
            matrix.clone()
        })
    }

    pub fn for_layouts(
        input: &SpeakerLayout,
        output: &SpeakerLayout,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        Self::build(
            input.channels() * output.channels() * size_of::<f32>(),
            memory,
            || ChannelMixMatrix::for_layouts(input, output),
        )
    }

    fn build(
        samples: usize,
        memory: &AudioMemory,
        create: impl FnOnce() -> ChannelMixMatrix,
    ) -> Result<Self, AudioError> {
        let bytes = crate::memory::arc_storage_bytes::<Shared>()
            .checked_add(samples)
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(crate::AudioError::InvalidParameter {
                name: "matrix storage",
                reason: "capacity exceeds the addressable range",
            })?;
        let storage = memory.reserve(AudioMemoryCategory::Dsp, bytes as u64)?;
        Ok(Self(Arc::new(Shared {
            matrix: create(),
            _storage: storage,
        })))
    }
}

impl Deref for PreparedMixMatrix {
    type Target = ChannelMixMatrix;

    fn deref(&self) -> &Self::Target {
        &self.0.matrix
    }
}

#[cfg(test)]
#[path = "../tests/prepared_mix_matrix.rs"]
mod tests;
