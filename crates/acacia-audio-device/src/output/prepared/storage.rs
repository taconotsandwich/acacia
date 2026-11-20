use super::Block;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
use std::sync::Arc;

/// Admission covers both replacement queues while the old queues still exist.
/// Block reservations leave with their allocations when ownership is transferred.
pub(super) struct Storage {
    pub(super) queues: Arc<MemoryReservation>,
    pub(super) free: MemoryReservation,
    blocks: MemoryReservation,
    block_bytes: usize,
    samples: usize,
}

impl Storage {
    test_access! {
        pub(super) fn new(
            memory: &AudioMemory,
            frames: usize,
            channels: usize,
            capacity: usize,
            added_blocks: usize,
        ) -> Result<Self, AudioError> {
            let invalid = || AudioError::InvalidParameter {
                name: "output transport",
                reason: "requires nonzero representable capacity and 1..=64 channels",
            };
            if frames == 0
                || !(1..=64).contains(&channels)
                || capacity == 0
                || capacity > usize::MAX / 2
                || added_blocks > capacity
            {
                return Err(invalid());
            }
            let samples = frames.checked_mul(channels).ok_or_else(invalid)?;
            let block_bytes = samples
                .checked_mul(size_of::<f32>())
                .and_then(|bytes| bytes.checked_add(size_of::<Block>()))
                .ok_or_else(invalid)?;
            let free_bytes = capacity
                .checked_mul(size_of::<Box<Block>>())
                .ok_or_else(invalid)?;
            let queue_bytes = free_bytes
                .checked_add(acacia_audio_core::memory::arc_storage_bytes::<
                    rtrb::RingBuffer<Box<Block>>,
                >())
                .and_then(|bytes| bytes.checked_mul(2))
                .and_then(|bytes| {
                    bytes.checked_add(acacia_audio_core::memory::arc_storage_bytes::<
                        MemoryReservation,
                    >())
                })
                .ok_or_else(invalid)?;
            let bytes = block_bytes
                .checked_mul(added_blocks)
                .and_then(|bytes| bytes.checked_add(free_bytes))
                .and_then(|bytes| bytes.checked_add(queue_bytes))
                .filter(|bytes| *bytes <= isize::MAX as usize)
                .ok_or_else(invalid)?;
            let mut reservation = memory.reserve(AudioMemoryCategory::Streams, bytes as u64)?;
            let queues = Arc::new(reservation.split(queue_bytes as u64));
            let free = reservation.split(free_bytes as u64);
            Ok(Self {
                queues,
                free,
                blocks: reservation,
                block_bytes,
                samples,
            })
        }
    }

    pub(super) fn block(&mut self) -> Box<Block> {
        let reservation = self.blocks.split(self.block_bytes as u64);
        Box::new(Block {
            samples: vec![0.0; self.samples].into_boxed_slice(),
            playback: Default::default(),
            frames: 0,
            start: 0,
            generation: 0,
            _reservation: reservation,
        })
    }
}
