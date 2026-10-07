use std::sync::Arc;

use super::{Progress, Shared, Tap};
use crate::memory::MemoryReservation;
use crate::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory};

#[derive(Default)]
pub(super) struct Reservations {
    pub(super) tap: Option<MemoryReservation>,
    pub(super) shared: Option<MemoryReservation>,
    pub(super) progress: Option<MemoryReservation>,
    pub(super) ring: Option<Arc<MemoryReservation>>,
    pub(super) output: Option<Export>,
}

pub(super) struct Export {
    memory: AudioMemory,
    reservation: MemoryReservation,
}

impl Export {
    pub(super) fn finish(
        self,
        samples: usize,
        build: impl FnOnce() -> Result<AudioClip, AudioError>,
    ) -> AudioClip {
        self.memory
            .allocate_clip(
                samples as u64 * (2 * size_of::<f32>()) as u64,
                Some(self.reservation),
                build,
            )
            .expect("recording start reserved the maximum clip export and validated its layout")
    }
}

impl Reservations {
    pub(super) fn new(
        memory: Option<&AudioMemory>,
        ring_samples: usize,
        output_samples: usize,
    ) -> Result<Self, AudioError> {
        let bytes = ring_samples
            .checked_mul(size_of::<f32>())
            .and_then(|bytes| {
                bytes.checked_add(
                    size_of::<rtrb::RingBuffer<f32>>()
                        + size_of::<MemoryReservation>()
                        + size_of::<Shared>()
                        + size_of::<Progress>()
                        + size_of::<Tap>(),
                )
            })
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or(AudioError::InvalidParameter {
                name: "recording memory",
                reason: "allocation capacity overflows",
            })?;
        let Some(memory) = memory else {
            return Ok(Self::default());
        };
        let mut reservation = memory.reserve(AudioMemoryCategory::Recording, bytes as u64)?;
        // Finishing briefly owns both a Vec and its new Arc slice. Admit that
        // overlap now so a valid take can always be exported at the limit.
        let output = Export {
            memory: memory.clone(),
            reservation: memory.reserve(
                AudioMemoryCategory::Samples,
                output_samples as u64 * (2 * size_of::<f32>()) as u64,
            )?,
        };
        Ok(Self {
            tap: Some(reservation.split(size_of::<Tap>() as u64)),
            shared: Some(reservation.split(size_of::<Shared>() as u64)),
            progress: Some(reservation.split(size_of::<Progress>() as u64)),
            ring: Some(Arc::new(reservation)),
            output: Some(output),
        })
    }
}
