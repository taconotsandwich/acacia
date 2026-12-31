use acacia_audio_core::AudioClipMetadataInternal;
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::{AudioClip, AudioClipData, AudioClipLoadType, AudioClipMetadata, AudioError, AudioMemory};

pub(super) fn prepare(
    samples: Vec<f32>,
    sample_rate: u32,
    channels: u16,
    memory: &AudioMemory,
) -> Result<AudioClip, AudioError> {
    super::validate_pcm(&samples, sample_rate, channels)?;
    // Vec-to-Arc conversion temporarily retains both allocations. Transfer the
    // sample reservation to the shared payload registry before releasing it.
    let working = (samples.capacity() as u64 + samples.len() as u64) * size_of::<f32>() as u64;
    memory.allocate_clip(working, None, || {
        let frames = (samples.len() / usize::from(channels)) as u64;
        Ok(acacia_audio_core::engine::clip_with_metadata(
            AudioClipMetadata::prepared_default(memory)?,
            AudioClipLoadType::Buffer,
            AudioClipData::Buffer(samples.into()),
            sample_rate,
            channels,
            frames,
            frames as f64 / f64::from(sample_rate),
        ))
    })
}

#[cfg(test)]
#[path = "../tests/source_pcm.rs"]
mod tests;
