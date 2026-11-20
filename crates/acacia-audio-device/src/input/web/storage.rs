use acacia_audio_core::memory::AudioMemoryInternal;
use std::rc::Rc;

use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};
test_access! {

pub(super) fn reserve(
    memory: &AudioMemory,
    frames: u32,
    channels: u16,
    buffers: u32,
) -> Result<Rc<MemoryReservation>, AudioError> {
    // The transferable pool owns `buffers` payloads, including the active
    // worklet block. The main-thread copy owns one additional PCM payload.
    let bytes = u128::from(frames)
        * u128::from(channels)
        * (u128::from(buffers) + 1)
        * size_of::<f32>() as u128
        + size_of::<MemoryReservation>() as u128
        + size_of::<[usize; 2]>() as u128;
    if frames == 0 || channels == 0 || channels > 64 || buffers < 2 || bytes > isize::MAX as u128 {
        return Err(AudioError::InvalidParameter {
            name: "capture transfer buffers",
            reason: "invalid format or allocation capacity overflows",
        });
    }
    Ok(Rc::new(
        memory.reserve(AudioMemoryCategory::Streams, bytes as u64)?,
    ))
}
}

#[cfg(test)]
#[path = "../../tests/input/web_storage.rs"]
pub(crate) mod tests;
