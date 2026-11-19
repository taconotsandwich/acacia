use crate::memory::MemoryReservation;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{Arc, atomic::AtomicBool};

pub(super) struct WorkerControl {
    pub(super) stopped: AtomicBool,
    #[cfg(target_arch = "wasm32")]
    pub(super) failed: AtomicBool,
    _reservation: MemoryReservation,
}

impl WorkerControl {
    pub(super) fn new(memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let reservation = memory.reserve(
            AudioMemoryCategory::Streams,
            crate::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(Arc::new(Self {
            stopped: AtomicBool::new(false),
            #[cfg(target_arch = "wasm32")]
            failed: AtomicBool::new(false),
            _reservation: reservation,
        }))
    }
}

#[cfg(test)]
#[path = "../../tests/output/worker/control.rs"]
mod tests;
