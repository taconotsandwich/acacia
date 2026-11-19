use crate::{AudioError, Waveform};
use serde::{Deserialize, Serialize};

#[path = "oscillator_tables.rs"]
mod tables;

/// A live oscillator rendered at the mixer rate. The nominal amplitude is 0.5;
/// band-limiting square and saw waves can overshoot their nominal peak. Voice
/// playback rate changes its frequency; effective frequencies are limited below
/// Nyquist. Noise ignores frequency.
#[derive(Debug, Clone, Copy, PartialEq, Serialize, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct OscillatorOptions {
    pub waveform: Waveform,
    pub frequency: f64,
    pub noise_seed: u32,
}

impl Default for OscillatorOptions {
    fn default() -> Self {
        Self {
            waveform: Waveform::Sine,
            frequency: 440.0,
            noise_seed: 0x9E37_79B9,
        }
    }
}

impl OscillatorOptions {
    pub fn validate(self, sample_rate: u32) -> Result<(), AudioError> {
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
    options: OscillatorOptions,
    phase: f64,
    noise: u32,
    tables: &'static tables::BandlimitedTables,
}

#[derive(Serialize, Deserialize)]
struct Snapshot {
    options: OscillatorOptions,
    phase: f64,
    noise: u32,
}

impl Oscillator {
    pub(crate) fn prepare() {
        tables::BandlimitedTables::shared();
    }

    pub(crate) fn options(&self) -> OscillatorOptions {
        self.options
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            options: self.options,
            phase: self.phase,
            noise: self.noise,
        }
    }

    pub(crate) fn snapshot_size(&self) -> Result<usize, crate::DspSnapshotError> {
        postcard::experimental::serialized_size(&(*b"OSCL", self.snapshot()))
            .map_err(|_| crate::DspSnapshotError::InvalidState)
    }

    pub(crate) fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, crate::DspSnapshotError> {
        crate::dsp::snapshot::write_value((*b"OSCL", self.snapshot()), output)
    }

    pub(crate) fn load_snapshot(&mut self, bytes: &[u8]) -> Result<(), crate::DspSnapshotError> {
        let ((magic, saved), remaining): (([u8; 4], Snapshot), _) =
            postcard::take_from_bytes(bytes).map_err(|_| crate::DspSnapshotError::InvalidState)?;
        if magic != *b"OSCL"
            || !remaining.is_empty()
            || saved.options != self.options
            || Self::validate_phase(saved.phase).is_err()
            || saved.noise == 0
        {
            return Err(crate::DspSnapshotError::InvalidState);
        }
        self.phase = saved.phase;
        self.noise = saved.noise;
        Ok(())
    }

    pub(crate) fn validate_phase(phase: f64) -> Result<(), AudioError> {
        if !(0.0..1.0).contains(&phase) {
            return Err(AudioError::InvalidParameter {
                name: "phase",
                reason: "must be a finite fraction of one cycle in [0, 1)",
            });
        }
        Ok(())
    }

    pub(crate) fn reset_phase(&mut self, phase: f64) {
        if Self::validate_phase(phase).is_ok() {
            self.phase = phase;
        }
    }

    pub(crate) fn new(options: OscillatorOptions) -> Self {
        Self {
            options,
            phase: 0.0,
            noise: options.noise_seed.max(1),
            tables: tables::BandlimitedTables::shared(),
        }
    }

    pub(crate) fn set_options(&mut self, options: OscillatorOptions) {
        if options.noise_seed != self.options.noise_seed {
            self.noise = options.noise_seed.max(1);
        }
        self.options = options;
    }

    pub(crate) fn sample(&mut self, sample_rate: u32, playback_rate: f32) -> f32 {
        let step = (self.options.frequency * f64::from(playback_rate) / f64::from(sample_rate))
            .clamp(0.0, 0.499);
        let value = match self.options.waveform {
            Waveform::Sawtooth | Waveform::Square | Waveform::Triangle => {
                self.tables.sample(self.options.waveform, self.phase, step)
            }
            waveform => waveform.sample(self.phase, &mut self.noise),
        };
        self.phase = (self.phase + step).fract();
        (value * 0.5) as f32
    }
}

#[cfg(test)]
#[path = "../tests/voice/oscillator.rs"]
mod tests;
