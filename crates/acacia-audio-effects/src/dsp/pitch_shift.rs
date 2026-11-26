use super::{
    DspEffect, DspEffectKind, DspParam, DspSnapshotError, MAX_CHANNELS, clamp_param, defaults,
    input_samples, snapshot,
};
use crate::time_pitch::TimePitchProcessor;
use acacia_audio_core::memory::buffer::DspBuffer;
use acacia_audio_core::{AudioError, AudioMemory};

mod state;

/// Phase-locked spectral transposition followed by band-limited resampling.
/// The same prepared source processor supplies independent tempo and pitch.
pub struct PitchShift {
    values: [f32; 2],
    channels: usize,
    processor: TimePitchProcessor,
    dry: DspBuffer<f32>,
    elapsed: u64,
    pristine_unity: bool,
}

impl PitchShift {
    pub const SEMITONES: usize = 0;
    pub const MIX: usize = 1;
    pub const PARAMS: &'static [DspParam] = &[
        DspParam::new("semitones", -24.0, 24.0, 0.0),
        DspParam::new("mix", 0.0, 1.0, 1.0),
    ];

    pub fn new(
        channels: usize,
        sample_rate: u32,
        memory: &AudioMemory,
    ) -> Result<Self, AudioError> {
        let channels = channels.clamp(1, MAX_CHANNELS);
        Ok(Self {
            values: defaults(Self::PARAMS),
            channels,
            processor: TimePitchProcessor::new(
                channels,
                sample_rate,
                crate::time_pitch::WINDOW,
                memory,
            )?,
            dry: DspBuffer::filled(
                (TimePitchProcessor::pitch_latency() + 1) * channels,
                0.0,
                memory,
            )?,
            elapsed: 0,
            pristine_unity: true,
        })
    }

    pub const fn latency_frames(&self) -> usize {
        TimePitchProcessor::pitch_latency()
    }
}

impl DspEffect for PitchShift {
    fn process(
        &mut self,
        buffer: &mut [f32],
        frames: usize,
        channels: usize,
        _sample_rate: u32,
        _sidechain: Option<crate::dsp::DspSidechain<'_>>,
    ) {
        let Some(samples) = input_samples(buffer, frames, channels) else {
            return;
        };
        let ratio = 2f64.powf(f64::from(self.values[Self::SEMITONES]) / 12.0);
        self.pristine_unity &= ratio == 1.0;
        let latency = self.latency_frames();
        for frame in samples.chunks_exact_mut(channels) {
            let mut source = [0.0; MAX_CHANNELS];
            let count = self.channels.min(channels);
            source[..count].copy_from_slice(&frame[..count]);
            super::flush_non_finite(&mut source[..count]);
            let write = (self.elapsed % (latency + 1) as u64) as usize * self.channels;
            self.dry[write..write + self.channels].copy_from_slice(&source[..self.channels]);
            assert!(self.processor.push(&source[..self.channels], 1.0, ratio));
            let mut wet = [0.0; MAX_CHANNELS];
            if self.elapsed >= latency as u64 {
                let _ = self.processor.pop(&mut wet[..self.channels]);
            }
            let read = ((self.elapsed + 1) % (latency + 1) as u64) as usize * self.channels;
            for (channel, sample) in frame.iter_mut().take(self.channels).enumerate() {
                let dry = self.dry[read + channel];
                let wet = if self.pristine_unity {
                    dry
                } else {
                    wet[channel]
                };
                *sample = dry * (1.0 - self.values[Self::MIX]) + wet * self.values[Self::MIX];
            }
            self.elapsed += 1;
        }
    }
    fn reset(&mut self) {
        self.processor.reset();
        self.dry.fill(0.0);
        self.elapsed = 0;
        self.pristine_unity = true;
    }
    fn latency_frames(&self) -> usize {
        PitchShift::latency_frames(self)
    }
    fn tail_samples(&self) -> usize {
        self.latency_frames() + crate::time_pitch::WINDOW * 4
    }
    fn set_param(&mut self, index: usize, value: crate::dsp::DspValue<'_>) -> bool {
        let Some(value) = clamp_param(Self::PARAMS, index, value) else {
            return false;
        };
        self.values[index] = value;
        true
    }
    fn param(&self, index: usize) -> Option<crate::dsp::DspValue<'_>> {
        self.values.get(index).copied().map(Into::into)
    }
    fn params(&self) -> &'static [DspParam] {
        Self::PARAMS
    }
    fn name(&self) -> &str {
        DspEffectKind::PitchShift.name()
    }
    fn kind(&self) -> DspEffectKind {
        DspEffectKind::PitchShift
    }
    fn snapshot_size(&self) -> Result<usize, DspSnapshotError> {
        snapshot::size(self.kind(), self.snapshot_state())
    }
    fn write_snapshot(&self, output: &mut dyn std::io::Write) -> Result<usize, DspSnapshotError> {
        snapshot::write(self.kind(), self.snapshot_state(), output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        self.restore_state(input)
    }
}

#[cfg(test)]
#[path = "../tests/dsp/pitch_shift.rs"]
mod tests;
