use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::Arc;

use super::{Progress, Shared, Tap};
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioClip, AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

#[derive(Default)]
pub(super) struct Reservations {
    pub(super) tap: Option<MemoryReservation>,
    pub(super) shared: Option<MemoryReservation>,
    pub(super) progress: Option<MemoryReservation>,
    pub(super) ring: Option<Arc<MemoryReservation>>,
    pub(super) output: Option<Export>,
}
}

pub(super) struct Export {
    sample: acacia_audio_core::memory::SampleExport,
    reservation: MemoryReservation,
}

impl Export {
    pub(super) fn finish(
        mut self,
        build: impl FnOnce(Arc<acacia_audio_core::AudioClipMetadata>) -> AudioClip,
    ) -> AudioClip {
        let clip = build(self.sample.metadata());
        self.sample
            .admit(&clip, &mut self.reservation)
            .expect("recording start prepaid the clip data, metadata and registry entries");
        clip
    }
}

impl Reservations {
    test_access! {
        pub(super) fn new(
            memory: Option<&AudioMemory>,
            ring_samples: usize,
            output_samples: usize,
            layout: &acacia_audio_core::SpeakerLayout,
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
            let samples = memory.reserve(
                AudioMemoryCategory::Samples,
                output_samples as u64 * (2 * size_of::<f32>()) as u64,
            )?;
            let output = Export {
                sample: memory.reserve_sample_export(layout)?,
                reservation: samples,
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
}
