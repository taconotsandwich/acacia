use acacia_audio_core::WaveformInternal;
use acacia_audio_core::engine::ValidateAt;
use acacia_audio_core::{AudioError, AudioWaveform};
use serde::{Deserialize, Serialize};

#[path = "oscillator_tables.rs"]
#[cfg(feature = "test-support")]
pub mod tables;
#[path = "oscillator_tables.rs"]
#[cfg(not(feature = "test-support"))]
mod tables;

/// A live oscillator rendered at the mixer rate. The nominal amplitude is 0.5;
/// band-limiting square and saw waves can overshoot their nominal peak. Voice
/// playback rate changes its frequency; effective frequencies are limited below
/// Nyquist. Noise ignores frequency.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
#[non_exhaustive]
pub struct AudioOscillatorOptions {
    pub waveform: AudioWaveform,
    pub frequency: f64,
    pub noise_seed: u32,
}

impl AudioOscillatorOptions {
    /// Replaces [`Self::waveform`].
    pub fn with_waveform(mut self, waveform: AudioWaveform) -> Self {
        self.waveform = waveform;
        self
    }

    /// Replaces [`Self::frequency`].
    pub fn with_frequency(mut self, frequency: f64) -> Self {
        self.frequency = frequency;
        self
    }

    /// Replaces [`Self::noise_seed`].
    pub fn with_noise_seed(mut self, noise_seed: u32) -> Self {
        self.noise_seed = noise_seed;
        self
    }
}

impl Default for AudioOscillatorOptions {
    fn default() -> Self {
        Self {
            waveform: AudioWaveform::Sine,
            frequency: 440.0,
            noise_seed: 0x9E37_79B9,
        }
    }
}

impl ValidateAt<u32> for AudioOscillatorOptions {
    type Output = ();

    fn validate_at(&self, sample_rate: u32) -> Result<Self::Output, AudioError> {
        if sample_rate == 0
            || !self.frequency.is_finite()
            || self.frequency <= 0.0
            || self.frequency >= f64::from(sample_rate) * 0.5
        {
            return Err(AudioError::InvalidParameter {
                name: "frequency",
                reason: "must be finite, positive, and below the mixer Nyquist frequency",
            });
        }
        Ok(())
    }
}

#[derive(Debug)]
pub struct Oscillator {
    options: AudioOscillatorOptions,
    phase: f64,
    noise: u32,
    tables: &'static tables::BandlimitedTables,
}
#[derive(Serialize, Deserialize)]
pub struct Snapshot {
    #[cfg(feature = "test-support")]
    pub options: AudioOscillatorOptions,
    #[cfg(not(feature = "test-support"))]
    options: AudioOscillatorOptions,
    #[cfg(feature = "test-support")]
    pub phase: f64,
    #[cfg(not(feature = "test-support"))]
    phase: f64,
    #[cfg(feature = "test-support")]
    pub noise: u32,
    #[cfg(not(feature = "test-support"))]
    noise: u32,
}

impl Oscillator {
    pub fn prepare() {
        tables::BandlimitedTables::shared();
    }

    pub fn options(&self) -> AudioOscillatorOptions {
        self.options
    }
    pub fn snapshot(&self) -> Snapshot {
        Snapshot {
            options: self.options,
            phase: self.phase,
            noise: self.noise,
        }
    }

    pub fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        postcard::experimental::serialized_size(&(*b"OSCL", self.snapshot()))
            .map_err(|_| acacia_audio_effects::AudioProcessorSnapshotError::InvalidState)
    }

    pub fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        acacia_audio_effects::effects::snapshot::write_value((*b"OSCL", self.snapshot()), output)
    }

    pub fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), acacia_audio_effects::AudioProcessorSnapshotError> {
        let ((magic, saved), remaining): (([u8; 4], Snapshot), _) = postcard::take_from_bytes(bytes)
            .map_err(|_| acacia_audio_effects::AudioProcessorSnapshotError::InvalidState)?;
        if magic != *b"OSCL"
            || !remaining.is_empty()
            || saved.options != self.options
            || Self::validate_phase(saved.phase).is_err()
            || saved.noise == 0
        {
            return Err(acacia_audio_effects::AudioProcessorSnapshotError::InvalidState);
        }
        self.phase = saved.phase;
        self.noise = saved.noise;
        Ok(())
    }

    pub fn reset_phase(&mut self, phase: f64) {
        if Self::validate_phase(phase).is_ok() {
            self.phase = phase;
        }
    }

    pub fn new(options: AudioOscillatorOptions) -> Self {
        Self {
            options,
            phase: 0.0,
            noise: options.noise_seed.max(1),
            tables: tables::BandlimitedTables::shared(),
        }
    }

    pub fn set_options(&mut self, options: AudioOscillatorOptions) {
        if options.noise_seed != self.options.noise_seed {
            self.noise = options.noise_seed.max(1);
        }
        self.options = options;
    }

    pub fn sample(&mut self, sample_rate: u32, playback_rate: f32) -> f32 {
        let step = (self.options.frequency * f64::from(playback_rate) / f64::from(sample_rate)).clamp(0.0, 0.499);
        let value = match self.options.waveform {
            AudioWaveform::Sawtooth | AudioWaveform::Square | AudioWaveform::Triangle => {
                self.tables.sample(self.options.waveform, self.phase, step)
            }
            waveform => waveform.sample(self.phase, &mut self.noise),
        };
        self.phase = (self.phase + step).fract();
        (value * 0.5) as f32
    }
}

pub trait OscillatorInternal: Sized {
    fn validate_phase(phase: f64) -> Result<(), AudioError>;
}

impl OscillatorInternal for Oscillator {
    fn validate_phase(phase: f64) -> Result<(), AudioError> {
        if !(0.0..1.0).contains(&phase) {
            return Err(AudioError::InvalidParameter {
                name: "phase",
                reason: "must be a finite fraction of one cycle in [0, 1)",
            });
        }
        Ok(())
    }
}

#[cfg(test)]
#[path = "../tests/voice/oscillator.rs"]
mod tests;
