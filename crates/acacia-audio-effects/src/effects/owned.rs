use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectParameterRange, AudioEffectParameterValue,
    AudioEffectProcessor, AudioProcessorSnapshotError,
};
use acacia_audio_core::memory::AudioMemoryInternal;
use acacia_audio_core::memory::MemoryReservation;
use acacia_audio_core::{AudioError, AudioMemory, AudioMemoryCategory};

struct OwnedEffect<T> {
    processor: T,
    _storage: MemoryReservation,
}

pub(super) fn build<T: AudioEffectProcessor>(
    memory: &AudioMemory,
    create: impl FnOnce() -> Result<T, AudioError>,
) -> Result<Box<dyn AudioEffectProcessor>, AudioError> {
    let storage = memory.reserve(AudioMemoryCategory::Dsp, size_of::<OwnedEffect<T>>() as u64)?;
    let processor = create()?;
    Ok(Box::new(OwnedEffect {
        processor,
        _storage: storage,
    }))
}

impl<T: AudioEffectProcessor> AudioEffectProcessor for OwnedEffect<T> {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        rate: u32,
        sidechain: Option<super::AudioEffectSidechain<'_>>,
    ) {
        self.processor.process(buffer, frames, channels, rate, sidechain);
    }

    fn sidechain(&self) -> Option<acacia_audio_core::AudioBusId> {
        self.processor.sidechain()
    }

    fn set_sidechain(&mut self, key: Option<acacia_audio_core::AudioBusId>) -> bool {
        self.processor.set_sidechain(key)
    }

    fn reset(&mut self) {
        self.processor.reset();
    }

    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        self.processor.snapshot_size()
    }

    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        self.processor.write_snapshot(output)
    }

    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        self.processor.restore_snapshot(input)
    }

    fn tail_samples(&self) -> usize {
        self.processor.tail_samples()
    }

    fn tail_samples_with_params(&self, ranges: &[AudioEffectParameterRange]) -> usize {
        self.processor.tail_samples_with_params(ranges)
    }

    fn latency_frames(&self) -> usize {
        self.processor.latency_frames()
    }

    fn set_param(&mut self, index: usize, value: AudioEffectParameterValue<'_>) -> bool {
        self.processor.set_param(index, value)
    }

    fn param(&self, index: usize) -> Option<AudioEffectParameterValue<'_>> {
        self.processor.param(index)
    }

    fn params(&self) -> &[AudioEffectParameterInfo] {
        self.processor.params()
    }

    fn name(&self) -> &str {
        self.processor.name()
    }

    fn kind(&self) -> AudioEffectKind {
        self.processor.kind()
    }
}

#[cfg(test)]
#[path = "../tests/effects/factory_memory.rs"]
mod tests;
