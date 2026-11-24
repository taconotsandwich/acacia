use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

use crate::mixer::analysis::AudioAnalyzer;
use acacia_audio_core::AudioError;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[repr(u8)]
pub enum EnvelopeMode {
    /// Follow the largest absolute sample across channels.
    #[default]
    Peak = 0,
    /// Follow the mean squared sample across channels, then take its square root.
    Rms = 1,
}

#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct EnvelopeOptions {
    /// One-pole time constant in milliseconds (63.2% of an amplitude/power step).
    /// Zero follows a rising level immediately.
    pub attack_ms: f32,
    /// One-pole decay time constant; zero follows a falling level immediately.
    pub release_ms: f32,
    /// Frames between publications; smoothing still advances on every sample.
    pub hop_size: usize,
    pub mode: EnvelopeMode,
}

impl Default for EnvelopeOptions {
    fn default() -> Self {
        Self {
            attack_ms: 10.0,
            release_ms: 100.0,
            hop_size: 256,
            mode: EnvelopeMode::Peak,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct EnvelopeSnapshot {
    /// Linear amplitude, including in RMS mode. Values may exceed full scale.
    pub level: f32,
    pub sample_rate: u32,
    /// Clock immediately after the sample that produced this reading.
    pub dsp_sample: u64,
    pub sequence: u64,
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
        self.sequence
            .store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        self.level.store(level.to_bits(), Ordering::Relaxed);
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(2), Ordering::Release);
    }

    pub fn read(&self) -> Option<EnvelopeSnapshot> {
        for _ in 0..1024 {
            let before = self.sequence.load(Ordering::Acquire);
            if before == 0 {
                return None;
            }
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let snapshot = EnvelopeSnapshot {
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
    recording: crate::command_capture::AnalyzerRecording,
    shared: Arc<EnvelopeShared>,
    options: EnvelopeOptions,
    sample_rate: u32,
    attack: f64,
    release: f64,
    level: f64,
    since_hop: usize,
    dsp_sample: u64,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl EnvelopeOptions {
    test_access! {
        pub(crate) fn validate(&self, sample_rate: u32) -> Result<(), AudioError> {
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
}

impl EnvelopeAnalyzer {
    pub fn new(
        options: &EnvelopeOptions,
        sample_rate: u32,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        options.validate(sample_rate)?;
        let reservation = super::memory::AnalysisReservation::new(
            memory,
            size_of::<Self>(),
            size_of::<EnvelopeShared>(),
        )?;
        let mut analyzer = Self {
            recording: crate::command_capture::AnalyzerRecording::new(
                crate::command_capture::RecordedAnalyzerDefinition::Envelope {
                    options: *options,
                    sample_rate,
                },
            ),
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
            EnvelopeMode::Peak => self.level,
            EnvelopeMode::Rms => self.level.max(0.0).sqrt(),
        };
        self.shared
            .publish(amplitude as f32, self.sample_rate, self.dsp_sample);
    }

    pub(super) fn finish_offline(&mut self) {
        if self.since_hop != 0 {
            self.since_hop = 0;
            self.publish();
        }
    }
}

impl AudioAnalyzer for EnvelopeAnalyzer {
    fn snapshot_size(&self) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        self.saved_size()
    }
    fn write_snapshot(
        &self,
        output: &mut dyn std::io::Write,
    ) -> Result<usize, acacia_audio_effects::DspSnapshotError> {
        self.write_saved(output)
    }
    fn restore_snapshot(
        &mut self,
        input: &[u8],
    ) -> Result<(), acacia_audio_effects::DspSnapshotError> {
        self.restore_saved(input)
    }
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        if channels == 0 || sample_rate == 0 {
            return;
        }
        let reset =
            sample_rate == self.sample_rate && self.shared.reset.swap(false, Ordering::AcqRel);
        let reset =
            self.recording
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
                EnvelopeMode::Peak => values.fold(0.0, f64::max),
                EnvelopeMode::Rms => {
                    values.map(|value| value * value).sum::<f64>() / channels as f64
                }
            };
            let coefficient = if target > self.level {
                self.attack
            } else {
                self.release
            };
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
    fn recording(&self) -> Option<&crate::command_capture::AnalyzerRecording> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut crate::command_capture::AnalyzerRecording> {
        Some(&mut self.recording)
    }
}

#[cfg(test)]
#[path = "../tests/analysis/envelope.rs"]
mod tests;
