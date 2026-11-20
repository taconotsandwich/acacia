use acacia_audio_core::memory::AudioMemoryInternal;
use std::ops::{Deref, DerefMut};
use std::sync::Arc;

use super::{CaptureShared, CaptureTap, storage_error};

use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

pub(super) struct Consumer {
    pub(super) inner: rtrb::Consumer<f32>,
    pub(super) _reservation: Option<Arc<MemoryReservation>>,
}
}

impl Deref for Consumer {
    type Target = rtrb::Consumer<f32>;
    fn deref(&self) -> &Self::Target {
        &self.inner
    }
}

impl DerefMut for Consumer {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.inner
    }
}

#[derive(Default)]
pub(super) struct Pair {
    pub(super) tap: Option<MemoryReservation>,
    pub(super) shared: Option<MemoryReservation>,
    pub(super) ring: Option<Arc<MemoryReservation>>,
}

impl Pair {
    pub(super) fn new(memory: Option<&AudioMemory>, samples: usize) -> Result<Self, AudioError> {
        let bytes = samples
            .checked_mul(size_of::<f32>())
            .and_then(|bytes| {
                bytes.checked_add(
                    size_of::<rtrb::RingBuffer<f32>>()
                        + size_of::<MemoryReservation>()
                        + size_of::<CaptureShared>()
                        + size_of::<CaptureTap>(),
                )
            })
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(storage_error)?;
        let Some(memory) = memory else {
            return Ok(Self::default());
        };
        let mut reservation = memory.reserve(AudioMemoryCategory::Recording, bytes as u64)?;
        Ok(Self {
            tap: Some(reservation.split(size_of::<CaptureTap>() as u64)),
            shared: Some(reservation.split(size_of::<CaptureShared>() as u64)),
            ring: Some(Arc::new(reservation)),
        })
    }
}

pub(super) fn writer(
    memory: Option<&AudioMemory>,
    samples: usize,
    channels: usize,
) -> Result<Option<MemoryReservation>, AudioError> {
    let bytes = samples
        .checked_mul(size_of::<f32>())
        .and_then(|bytes| bytes.checked_add(channels.checked_mul(size_of::<usize>())?))
        .and_then(|bytes| bytes.checked_add(super::wave::BUFFER_BYTES))
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or_else(storage_error)?;
    memory
        .map(|memory| memory.reserve(AudioMemoryCategory::Recording, bytes as u64))
        .transpose()
}

pub(super) struct WriterBuffers {
    pub(super) samples: Vec<f32>,
    pub(super) order: Vec<usize>,
    pub(super) _reservation: Option<MemoryReservation>,
}
