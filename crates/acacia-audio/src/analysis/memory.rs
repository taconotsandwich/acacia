use crate::memory::MemoryReservation;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};

pub(super) struct AnalysisReservation {
    pub analyzer: Option<MemoryReservation>,
    pub shared: Option<MemoryReservation>,
}

impl AnalysisReservation {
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

#[cfg(test)]
#[path = "../tests/analysis/memory.rs"]
mod tests;
