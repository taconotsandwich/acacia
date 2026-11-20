use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::{MemoryReservation, arc_storage_bytes};
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

pub(super) fn reserve<Owner, Element>(
    count: usize,
    memory: &AudioMemory,
) -> Result<MemoryReservation, AudioError> {
    let bytes = count
        .checked_mul(size_of::<Element>())
        .and_then(|bytes| bytes.checked_add(arc_storage_bytes::<Owner>()))
        .filter(|bytes| *bytes <= isize::MAX as usize)
        .ok_or(AudioError::InvalidParameter {
            name: "command capture storage",
            reason: "capacity exceeds the addressable range",
        })?;
    memory.reserve(AudioMemoryCategory::Recording, bytes as u64)
}
