use crate::memory::{MemoryReservation, arc_storage_bytes};
use crate::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::{
    Arc,
    atomic::{AtomicU64, AtomicUsize},
};

pub(super) struct FrameCounters {
    pub(super) requested_frames: AtomicUsize,
    pub(super) device_frames: AtomicUsize,
    pub(super) host_delay_frames: AtomicU64,
    _reservation: MemoryReservation,
}

impl FrameCounters {
    pub(super) fn new(
        initial_frames: usize,
        max_frames: usize,
        memory: &AudioMemory,
    ) -> Result<Arc<Self>, AudioError> {
        let reservation = memory.reserve(
            AudioMemoryCategory::Streams,
            arc_storage_bytes::<Self>() as u64,
        )?;
        Ok(Arc::new(Self {
            requested_frames: AtomicUsize::new(initial_frames.clamp(1, max_frames.max(1))),
            device_frames: AtomicUsize::new(initial_frames.max(1)),
            host_delay_frames: AtomicU64::new(0),
            _reservation: reservation,
        }))
    }
}

#[cfg(test)]
#[path = "../../tests/output/prepared/counters.rs"]
mod tests;
