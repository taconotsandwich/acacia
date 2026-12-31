use super::{
    AudioEffectKind, AudioEffectParameterInfo, AudioEffectProcessor, AudioProcessorSnapshotError, MAX_CHANNELS,
    clamp_param, defaults, flush_non_finite, input_samples, snapshot,
};
use crate::time_pitch::TimePitchProcessor;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

mod state;

const VOICES: usize = 2;

/// Two transposed copies of the input mixed with the dry signal. Each voice is
/// the prepared processor `PitchShift` runs, and both voices stay running at
/// any level so a level or mix change never restarts one. They share the delay
/// line that keeps the dry signal aligned with them.
pub struct Harmonizer {
    values: [f32; 5],
    channels: usize,
    voices: [TimePitchProcessor; VOICES],
    dry: DspBuffer<f32>,
    elapsed: u64,
    pristine_unity: [bool; VOICES],
}

impl Harmonizer {
    pub const VOICE_1_SEMITONES: usize = 0;
    pub const VOICE_1_LEVEL: usize = 1;
    pub const VOICE_2_SEMITONES: usize = 2;
    pub const VOICE_2_LEVEL: usize = 3;
    pub const MIX: usize = 4;
    pub const PARAMS: &'static [AudioEffectParameterInfo] = &[
        AudioEffectParameterInfo::new("voice_1_semitones", -24.0, 24.0, 7.0),
        AudioEffectParameterInfo::new("voice_1_level", 0.0, 1.0, 0.5),
        AudioEffectParameterInfo::new("voice_2_semitones", -24.0, 24.0, 12.0),
        AudioEffectParameterInfo::new("voice_2_level", 0.0, 1.0, 0.5),
        AudioEffectParameterInfo::new("mix", 0.0, 1.0, 0.5),
    ];

    pub fn new(channels: usize, sample_rate: u32, memory: &AudioMemory) -> Result<Self, AudioError> {
        let channels = channels.clamp(1, MAX_CHANNELS);
        let voice = || TimePitchProcessor::new(channels, sample_rate, crate::time_pitch::WINDOW, memory);
        Ok(Self {
            values: defaults(Self::PARAMS),
            channels,
            voices: [voice()?, voice()?],
            dry: DspBuffer::filled((TimePitchProcessor::pitch_latency() + 1) * channels, 0.0, memory)?,
            elapsed: 0,
            pristine_unity: [true; VOICES],
        })
    }

    pub const fn latency_frames(&self) -> usize {
        TimePitchProcessor::pitch_latency()
    }

    fn ratio(&self, voice: usize) -> f64 {
        let semitones = self.values[Self::VOICE_1_SEMITONES + voice * 2];
        2f64.powf(f64::from(semitones) / 12.0)
    }
}

impl AudioEffectProcessor for Harmonizer {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _sample_rate: u32,
        _sidechain: Option<crate::effects::AudioEffectSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        let ratios = [self.ratio(0), self.ratio(1)];
        let levels = [self.values[Self::VOICE_1_LEVEL], self.values[Self::VOICE_2_LEVEL]];
        for (pristine, ratio) in self.pristine_unity.iter_mut().zip(ratios) {
            *pristine &= ratio == 1.0;
        }
        let mix = self.values[Self::MIX];
        let latency = self.latency_frames();
        for frame in samples.chunks_exact_mut(channels) {
            let mut source = [0.0; MAX_CHANNELS];
            let count = self.channels.min(channels);
            source[..count].copy_from_slice(&frame[..count]);
            flush_non_finite(&mut source[..count]);
            let write = (self.elapsed % (latency + 1) as u64) as usize * self.channels;
            self.dry[write..write + self.channels].copy_from_slice(&source[..self.channels]);
            let read = ((self.elapsed + 1) % (latency + 1) as u64) as usize * self.channels;
            let dry = &self.dry[read..read + self.channels];
            let mut wet = [0.0; MAX_CHANNELS];
            for (index, voice) in self.voices.iter_mut().enumerate() {
                assert!(voice.push(&source[..self.channels], 1.0, ratios[index]));
                let mut shifted = [0.0; MAX_CHANNELS];
                if self.elapsed >= latency as u64 {
                    let _ = voice.pop(&mut shifted[..self.channels]);
                }
                let shifted = if self.pristine_unity[index] {
                    dry
                } else {
                    &shifted[..self.channels]
                };
                for (wet, shifted) in wet.iter_mut().zip(shifted) {
                    *wet += levels[index] * shifted;
                }
            }
            for (channel, sample) in frame.iter_mut().take(self.channels).enumerate() {
                *sample = dry[channel] * (1.0 - mix) + wet[channel] * mix;
            }
            flush_non_finite(&mut frame[..count]);
            self.elapsed += 1;
        }
    }
    fn reset(&mut self) {
        for voice in &mut self.voices {
            voice.reset();
        }
        self.dry.fill(0.0);
        self.elapsed = 0;
        self.pristine_unity = [true; VOICES];
    }
    fn latency_frames(&self) -> usize {
        Harmonizer::latency_frames(self)
    }
    fn tail_samples(&self) -> usize {
        self.latency_frames() + crate::time_pitch::WINDOW * 4
    }
    fn set_param(&mut self, index: usize, value: crate::effects::AudioEffectParameterValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::effects::AudioEffectParameterValue<'_>> {
        self.values.get(index).copied().map(Into::into)
    }
    fn params(&self) -> &'static [AudioEffectParameterInfo] {
        Self::PARAMS
    }
    fn name(&self) -> &str {
        crate::engine::effect_name(AudioEffectKind::Harmonizer)
    }
    fn kind(&self) -> AudioEffectKind {
        AudioEffectKind::Harmonizer
    }
    fn snapshot_size(&self) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, AudioProcessorSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), AudioProcessorSnapshotError> {
        self.restore_state(input)
    }
}

#[cfg(test)]
#[path = "../tests/effects/harmonizer.rs"]
mod tests;
