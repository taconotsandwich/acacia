use super::{PreparedStreamRequest, SharedDriver, StreamCounter, StreamDriver};

use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

pub(super) struct WorkerStorage {
    pub(super) driver: MemoryReservation,
    pub(super) shared: MemoryReservation,
    pub(super) queue: MemoryReservation,
    pub(super) counter: MemoryReservation,
}
}

impl WorkerStorage {
    pub(super) fn new(capacity: usize, memory: &AudioMemory) -> Result<Self, AudioError> {
        let mut storage = memory.reserve(AudioMemoryCategory::Streams, Self::bytes(capacity))?;
        Ok(Self {
            driver: storage.split(arc_storage_bytes::<StreamDriver>() as u64),
            shared: storage.split(Self::shared_bytes()),
            counter: storage.split(arc_storage_bytes::<StreamCounter>() as u64),
            queue: storage,
        })
    }
    test_access! {

        pub(super) fn shared_bytes() -> u64 {
            (arc_storage_bytes::<SharedDriver>() + arc_storage_bytes::<MemoryReservation>()) as u64
        }
    }

    test_access! {

        pub(super) fn bytes(capacity: usize) -> u64 {
            // The caller clamps capacity to at most 512. crossbeam-channel 0.5.17
            // stores a stamp beside each queued request. Its private bookkeeping
            // and the platform's thread allocations are outside engine storage.
            #[cfg(target_has_atomic = "64")]
            type Stamp = std::sync::atomic::AtomicU64;
            #[cfg(not(target_has_atomic = "64"))]
            type Stamp = std::sync::atomic::AtomicUsize;
            (capacity * size_of::<(Stamp, PreparedStreamRequest)>()
                + arc_storage_bytes::<StreamDriver>()
                + arc_storage_bytes::<StreamCounter>()) as u64
                + Self::shared_bytes()
        }
    }
}
