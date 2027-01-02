use acacia_audio_core::engine::ValidateAt;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

use crate::AudioAnalyzer;
use acacia_audio_core::AudioError;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
#[non_exhaustive]
pub enum AudioEnvelopeMode {
    /// Follow the largest absolute sample across channels.
    #[default]
    Peak = 0,
    /// Follow the mean squared sample across channels, then take its square root.
    Rms = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioEnvelopeOptions {
    /// One-pole time constant in milliseconds (63.2% of an amplitude/power step).
    /// Zero follows a rising level immediately.
    pub attack_ms: f32,
    /// One-pole decay time constant; zero follows a falling level immediately.
    pub release_ms: f32,
    /// Frames between publications; smoothing still advances on every sample.
    pub hop_size: usize,
    pub mode: AudioEnvelopeMode,
}

impl AudioEnvelopeOptions {
    /// Replaces [`Self::attack_ms`].
    pub fn with_attack_ms(mut self, attack_ms: f32) -> Self {
        self.attack_ms = attack_ms;
        self
    }

    /// Replaces [`Self::release_ms`].
    pub fn with_release_ms(mut self, release_ms: f32) -> Self {
        self.release_ms = release_ms;
        self
    }

    /// Replaces [`Self::hop_size`].
    pub fn with_hop_size(mut self, hop_size: usize) -> Self {
        self.hop_size = hop_size;
        self
    }

    /// Replaces [`Self::mode`].
    pub fn with_mode(mut self, mode: AudioEnvelopeMode) -> Self {
        self.mode = mode;
        self
    }
}

impl Default for AudioEnvelopeOptions {
    fn default() -> Self {
        Self {
            attack_ms: 10.0,
            release_ms: 100.0,
            hop_size: 256,
            mode: AudioEnvelopeMode::Peak,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct AudioEnvelopeSnapshot {
    /// Linear amplitude, including in RMS mode. Values may exceed full scale.
    pub level: f32,
    pub sample_rate: u32,
    /// Clock immediately after the sample that produced this reading.
    pub dsp_sample: u64,
    pub sequence: u64,
}

impl AudioEnvelopeSnapshot {
    /// Replaces [`Self::level`].
    pub fn with_level(mut self, level: f32) -> Self {
        self.level = level;
        self
    }

    /// Replaces [`Self::sample_rate`].
    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = sample_rate;
        self
    }

    /// Replaces [`Self::dsp_sample`].
    pub fn with_dsp_sample(mut self, dsp_sample: u64) -> Self {
        self.dsp_sample = dsp_sample;
        self
    }

    /// Replaces [`Self::sequence`].
    pub fn with_sequence(mut self, sequence: u64) -> Self {
        self.sequence = sequence;
        self
    }
}

#[derive(Debug, Default)]
pub struct EnvelopeShared {
    sequence: AtomicU64,
    level: AtomicU32,
    sample_rate: AtomicU32,
    dsp_sample: AtomicU64,
    reset: AtomicBool,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl EnvelopeShared {
    fn publish(&self, level: f32, sample_rate: u32, dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.level.store(level.to_bits(), Ordering::Relaxed);
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(2), Ordering::Release);
    }

    pub fn read(&self) -> Option<AudioEnvelopeSnapshot> {
        for _ in 0..1024 {
            let before = self.sequence.load(Ordering::Acquire);
            if before == 0 {
                return None;
            }
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let snapshot = AudioEnvelopeSnapshot {
                level: f32::from_bits(self.level.load(Ordering::Relaxed)),
                sample_rate: self.sample_rate.load(Ordering::Relaxed),
                dsp_sample: self.dsp_sample.load(Ordering::Relaxed),
                sequence: before / 2,
            };
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return Some(snapshot);
            }
        }
        None
    }

    pub fn request_reset(&self) {
        self.reset.store(true, Ordering::Release);
    }
}

pub struct EnvelopeAnalyzer {
    recording: crate::AnalysisRecording,
    shared: Arc<EnvelopeShared>,
    options: AudioEnvelopeOptions,
    sample_rate: u32,
    attack: f64,
    release: f64,
    level: f64,
    since_hop: usize,
    dsp_sample: u64,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl ValidateAt<u32> for AudioEnvelopeOptions {
    type Output = ();

    fn validate_at(&self, sample_rate: u32) -> Result<Self::Output, AudioError> {
        let options = self;
        if sample_rate == 0
            || !options.attack_ms.is_finite()
            || !(0.0..=60_000.0).contains(&options.attack_ms)
            || !options.release_ms.is_finite()
            || !(0.0..=60_000.0).contains(&options.release_ms)
            || !(1..=65_536).contains(&options.hop_size)
        {
            return Err(AudioError::InvalidParameter {
                name: "envelope",
                reason: "attack/release must be finite in 0..=60000 ms, hop size in 1..=65536, and sample rate positive",
            });
        }
        Ok(())
    }
}

impl EnvelopeAnalyzer {
    pub fn new(
        options: &AudioEnvelopeOptions,
        sample_rate: u32,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        options.validate_at(sample_rate)?;
        let reservation =
            crate::memory::AnalysisReservation::new(memory, size_of::<Self>(), size_of::<EnvelopeShared>())?;
        let mut analyzer = Self {
            recording: crate::AnalysisRecording::new(crate::RecordedAnalysisDefinition::Envelope {
                options: *options,
                sample_rate,
            }),
            shared: Arc::new(EnvelopeShared {
                _reservation: reservation.shared,
                ..Default::default()
            }),
            options: *options,
            sample_rate,
            attack: 0.0,
            release: 0.0,
            level: 0.0,
            since_hop: 0,
            dsp_sample: 0,
            _reservation: reservation.analyzer,
        };
        analyzer.retune(sample_rate);
        Ok(analyzer)
    }

    fn retune(&mut self, sample_rate: u32) {
        let coefficient = |ms: f32| {
            if ms == 0.0 {
                0.0
            } else {
                (-1000.0 / (f64::from(ms) * f64::from(sample_rate))).exp()
            }
        };
        self.sample_rate = sample_rate;
        self.attack = coefficient(self.options.attack_ms);
        self.release = coefficient(self.options.release_ms);
    }

    pub fn shared(&self) -> Arc<EnvelopeShared> {
        Arc::clone(&self.shared)
    }

    fn publish(&self) {
        let amplitude = match self.options.mode {
            AudioEnvelopeMode::Peak => self.level,
            AudioEnvelopeMode::Rms => self.level.max(0.0).sqrt(),
        };
        self.shared.publish(amplitude as f32, self.sample_rate, self.dsp_sample);
    }

    pub(super) fn finish_offline(&mut self) {
        if self.since_hop != 0 {
            self.since_hop = 0;
            self.publish();
        }
    }
}

impl AudioAnalyzer for EnvelopeAnalyzer {
    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        self.saved_size()
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::AudioProcessorSnapshotError> {
        self.write_saved(output)
    }
    fn restore_snapshot(&mut self, input: &[u8]) -> Result<(), acacia_audio_effects::AudioProcessorSnapshotError> {
        self.restore_saved(input)
    }
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        if channels == 0 || sample_rate == 0 {
            return;
        }
        let reset = sample_rate == self.sample_rate && self.shared.reset.swap(false, Ordering::AcqRel);
        let reset = self
            .recording
            .observe(samples.len(), channels, sample_rate, start_sample, reset);
        if sample_rate != self.sample_rate {
            self.retune(sample_rate);
            self.dsp_sample = start_sample;
            self.reset();
        } else if reset {
            self.dsp_sample = start_sample;
            self.reset();
        }
        for (index, frame) in samples.chunks_exact(channels).enumerate() {
            let values = frame.iter().map(|sample| {
                if sample.is_finite() {
                    f64::from(*sample).abs()
                } else {
                    0.0
                }
            });
            let target = match self.options.mode {
                AudioEnvelopeMode::Peak => values.fold(0.0, f64::max),
                AudioEnvelopeMode::Rms => values.map(|value| value * value).sum::<f64>() / channels as f64,
            };
            let coefficient = if target > self.level { self.attack } else { self.release };
            self.level = target + coefficient * (self.level - target);
            self.dsp_sample = start_sample.saturating_add(index as u64 + 1);
            self.since_hop += 1;
            if self.since_hop == self.options.hop_size {
                self.since_hop = 0;
                self.publish();
            }
        }
    }

    fn reset(&mut self) {
        self.recording.used();
        self.shared.reset.store(false, Ordering::Release);
        self.level = 0.0;
        self.since_hop = 0;
        self.shared.publish(0.0, self.sample_rate, self.dsp_sample);
    }

    fn name(&self) -> &'static str {
        "Envelope"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.recording)
    }
}

#[cfg(test)]
#[path = "tests/envelope.rs"]
mod tests;
