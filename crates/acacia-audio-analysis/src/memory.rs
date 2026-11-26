use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

pub(super) struct AnalysisReservation {
    pub analyzer: Option<MemoryReservation>,
    pub shared: Option<MemoryReservation>,
}

impl AnalysisReservation {
    #[cfg(feature = "analysis")]
    pub(super) fn grow_analyzer(&mut self, bytes: usize) -> Result<(), AudioError> {
        if let Some(reservation) = &mut self.analyzer {
            reservation.grow_to(bytes as u64)?;
        }
        Ok(())
    }

    pub(super) fn new(
        memory: Option<&AudioMemory>,
        analyzer_bytes: usize,
        shared_bytes: usize,
    ) -> Result<Self, AudioError> {
        let bytes =
            analyzer_bytes
                .checked_add(shared_bytes)
                .ok_or(AudioError::InvalidParameter {
                    name: "analysis memory",
                    reason: "allocation capacity overflows",
                })?;
        let mut analyzer = memory
            .map(|memory| memory.reserve(AudioMemoryCategory::Analysis, bytes as u64))
            .transpose()?;
        let shared = analyzer
            .as_mut()
            .map(|reservation| reservation.split(shared_bytes as u64));
        Ok(Self { analyzer, shared })
    }
}
