use crate::memory::MemoryReservation;
use crate::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{Arc, atomic::AtomicBool};

pub(super) struct DeviceFailure {
    pub(super) failed: AtomicBool,
    _reservation: MemoryReservation,
}

impl DeviceFailure {
    pub(super) fn new(memory: &AudioMemory) -> Result<Arc<Self>, AudioError> {
        let reservation = memory.reserve(
            AudioMemoryCategory::Streams,
            crate::memory::arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(Arc::new(Self {
            failed: AtomicBool::new(false),
            _reservation: reservation,
        }))
    }
}

#[cfg(test)]
#[path = "../../tests/output/device/failure.rs"]
mod tests;
