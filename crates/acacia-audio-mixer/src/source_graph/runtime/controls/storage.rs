use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{Arc, atomic::AtomicUsize};

use super::{Event, GraphInputReceipt};
use crate::GraphInterfacePin;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

#[derive(Debug)]
pub(super) struct Credits {
    pub(super) available: AtomicUsize,
    _storage: MemoryReservation,
}
}

test_access! {

pub(super) struct Storage {
    pub(super) credits: Arc<Credits>,
    pub(super) pending: MemoryReservation,
    pub(super) inputs: MemoryReservation,
}
}

impl Storage {
    pub(super) fn new(
        capacity: usize,
        inputs: &[GraphInterfacePin],
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        if !(1..=4096).contains(&capacity) {
            return Err(AudioError::InvalidParameter {
                name: "graph control capacity",
                reason: "must be in 1..=4096",
            });
        }
        let shared_bytes = capacity * size_of::<Event>()
            + (capacity + 1) * size_of::<Arc<GraphInputReceipt>>()
            + arc_storage_bytes::<rtrb::RingBuffer<Event>>()
            + arc_storage_bytes::<rtrb::RingBuffer<Arc<GraphInputReceipt>>>()
            + arc_storage_bytes::<Credits>();
        let pending_bytes = capacity * (size_of::<Event>() + size_of::<Arc<GraphInputReceipt>>());
        let invalid = || AudioError::InvalidParameter {
            name: "graph control storage",
            reason: "capacity exceeds the addressable range",
        };
        let input_bytes = inputs.iter().try_fold(
            inputs
                .len()
                .checked_mul(size_of::<GraphInterfacePin>())
                .ok_or_else(invalid)?,
            |bytes, input| {
                bytes
                    .checked_add(input.name.len())
                    .and_then(|bytes| bytes.checked_add(input.source.pin.len()))
                    .ok_or_else(invalid)
            },
        )?;
        let total = shared_bytes
            .checked_add(pending_bytes)
            .and_then(|bytes| bytes.checked_add(input_bytes))
            .filter(|bytes| *bytes <= isize::MAX as usize)
            .ok_or_else(invalid)?;
        let mut storage = memory.reserve(AudioMemoryCategory::Dsp, total as u64)?;
        let credits = Arc::new(Credits {
            available: AtomicUsize::new(capacity),
            _storage: storage.split(shared_bytes as u64),
        });
        Ok(Self {
            credits,
            inputs: storage.split(input_bytes as u64),
            pending: storage,
        })
    }
}
