use acacia_audio_core::memory::AudioMemoryInternal;
use std::sync::{
    Arc,
    atomic::{AtomicU64, Ordering},
};

/// Last completed render block. The ordinary VoiceMonitor also reports the
/// containing voice's scheduling, pause and lifetime state.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub struct MidiSamplerStatus {
    pub position_frames: u64,
    pub loop_count: u64,
    pub active_notes: u32,
    pub pending_messages: u32,
    pub messages: u64,
    pub unsupported_messages: u64,
    pub malformed_messages: u64,
    pub oversized_messages: u64,
    pub stolen_notes: u64,
    pub dropped_notes: u64,
    pub unmapped_notes: u64,
    pub rejected_messages: u64,
    pub late_messages: u64,
}
test_access! {

#[derive(Debug)]
struct Shared {
    sequence: AtomicU64,
    values: [AtomicU64; 13],
    _storage: acacia_audio_core::memory::MemoryReservation,
}
}

#[derive(Debug, Clone)]
pub struct MidiSamplerMonitor(Arc<Shared>);

impl MidiSamplerMonitor {
    pub(super) fn new(
        memory: &acacia_audio_core::AudioMemory,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let storage = memory.reserve(
            acacia_audio_core::AudioMemoryCategory::Dsp,
            acacia_audio_core::memory::arc_storage_bytes::<Shared>() as u64,
        )?;
        Ok(Self(Arc::new(Shared {
            sequence: AtomicU64::new(0),
            values: std::array::from_fn(|_| AtomicU64::new(0)),
            _storage: storage,
        })))
    }

    pub fn read(&self) -> MidiSamplerStatus {
        loop {
            let before = self.0.sequence.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let values = self
                .0
                .values
                .each_ref()
                .map(|value| value.load(Ordering::Relaxed));
            std::sync::atomic::fence(Ordering::Acquire);
            if before == self.0.sequence.load(Ordering::Relaxed) {
                return MidiSamplerStatus {
                    position_frames: values[0],
                    loop_count: values[1],
                    active_notes: values[2] as u32,
                    pending_messages: values[3] as u32,
                    messages: values[4],
                    unsupported_messages: values[5],
                    malformed_messages: values[6],
                    oversized_messages: values[7],
                    stolen_notes: values[8],
                    dropped_notes: values[9],
                    unmapped_notes: values[10],
                    rejected_messages: values[11],
                    late_messages: values[12],
                };
            }
        }
    }

    pub(super) fn publish(&self, status: MidiSamplerStatus) {
        self.0.sequence.fetch_add(1, Ordering::AcqRel);
        let values = [
            status.position_frames,
            status.loop_count,
            u64::from(status.active_notes),
            u64::from(status.pending_messages),
            status.messages,
            status.unsupported_messages,
            status.malformed_messages,
            status.oversized_messages,
            status.stolen_notes,
            status.dropped_notes,
            status.unmapped_notes,
            status.rejected_messages,
            status.late_messages,
        ];
        for (slot, value) in self.0.values.iter().zip(values) {
            slot.store(value, Ordering::Relaxed);
        }
        self.0.sequence.fetch_add(1, Ordering::Release);
    }
}
