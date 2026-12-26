use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicU64},
};

pub(super) struct WorkerControl {
    pub(super) stopped: AtomicBool,
    pub(super) turns: AtomicU64,
    #[cfg(target_arch = "wasm32")]
    pub(super) failed: AtomicBool,
    _reservation: MemoryReservation,
}

impl WorkerControl {
    pub(super) fn new(memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let reservation = memory.reserve(
            AudioMemoryCategory::Streams,
            acacia_audio_core::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(Arc::new(Self {
            stopped: AtomicBool::new(false),
            turns: AtomicU64::new(0),
            #[cfg(target_arch = "wasm32")]
            failed: AtomicBool::new(false),
            _reservation: reservation,
        }))
    }
}

#[cfg(test)]
#[path = "../../tests/output/worker/control.rs"]
pub(crate) mod tests;
