//! Logarithmically spaced analysis with a different window length per band.
//! Kernels are built on the control thread; rendering performs bounded dot
//! products over a preallocated mono history.

use acacia_audio_core::engine::ValidateAt;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

use crate::AudioAnalyzer;
use crate::AudioSpectrumWindow;
use acacia_audio_core::AudioError;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

const MAX_BANDS: usize = 256;
const MAX_WINDOW: usize = 65_536;
const MAX_COEFFICIENTS: usize = 1_048_576;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioConstantQOptions {
    pub min_hz: f32,
    pub bands: usize,
    pub bands_per_octave: usize,
    /// Frames between publications. The first hop uses zero-padded history.
    pub hop_size: usize,
    pub window: AudioSpectrumWindow,
}

impl AudioConstantQOptions {
    /// Replaces [`Self::min_hz`].
    pub fn with_min_hz(mut self, min_hz: f32) -> Self {
        self.min_hz = min_hz;
        self
    }

    /// Replaces [`Self::bands`].
    pub fn with_bands(mut self, bands: usize) -> Self {
        self.bands = bands;
        self
    }

    /// Replaces [`Self::bands_per_octave`].
    pub fn with_bands_per_octave(mut self, bands_per_octave: usize) -> Self {
        self.bands_per_octave = bands_per_octave;
        self
    }

    /// Replaces [`Self::hop_size`].
    pub fn with_hop_size(mut self, hop_size: usize) -> Self {
        self.hop_size = hop_size;
        self
    }

    /// Replaces [`Self::window`].
    pub fn with_window(mut self, window: AudioSpectrumWindow) -> Self {
        self.window = window;
        self
    }
}

impl Default for AudioConstantQOptions {
    fn default() -> Self {
        Self {
            min_hz: 55.0,
            bands: 84,
            bands_per_octave: 12,
            hop_size: 1024,
            window: AudioSpectrumWindow::Hann,
        }
    }
}

#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AudioConstantQSnapshot {
    /// Sine amplitudes, normalized by each band's window gain.
    pub magnitudes: Vec<f32>,
    /// Radians relative to the last sample analyzed (dsp_sample - 1).
    pub phases: Vec<f32>,
    pub min_hz: f32,
    pub bands_per_octave: usize,
    pub sample_rate: u32,
    /// Longest analysis window; lower bands respond more slowly.
    pub window_size: usize,
    pub dsp_sample: u64,
    pub sequence: u64,
}

impl AudioConstantQSnapshot {
    pub fn band_hz(&self, band: usize) -> f32 {
        if self.bands_per_octave == 0 {
            return 0.0;
        }
        self.min_hz * 2.0_f32.powf(band as f32 / self.bands_per_octave as f32)
    }

    pub fn peak(&self) -> Option<(f32, f32)> {
        self.magnitudes
            .iter()
            .copied()
            .enumerate()
            .reduce(|best, next| if next.1 > best.1 { next } else { best })
            .map(|(band, magnitude)| (self.band_hz(band), magnitude))
    }
}

#[derive(Debug)]
pub struct ConstantQShared {
    sequence: AtomicU64,
    dsp_sample: AtomicU64,
    magnitudes: Box<[AtomicU32]>,
    phases: Box<[AtomicU32]>,
    min_hz: f32,
    bands_per_octave: usize,
    sample_rate: u32,
    window_size: usize,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl ConstantQShared {
    fn new(
        options: &AudioConstantQOptions,
        sample_rate: u32,
        window_size: usize,
        reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    ) -> Self {
        Self {
            sequence: AtomicU64::new(0),
            dsp_sample: AtomicU64::new(0),
            magnitudes: (0..options.bands).map(|_| AtomicU32::new(0)).collect(),
            phases: (0..options.bands).map(|_| AtomicU32::new(0)).collect(),
            min_hz: options.min_hz,
            bands_per_octave: options.bands_per_octave,
            sample_rate,
            window_size,
            _reservation: reservation,
        }
    }

    fn publish(&self, magnitudes: &[f32], phases: &[f32], dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (to, from) in self.magnitudes.iter().zip(magnitudes) {
            to.store(from.to_bits(), Ordering::Relaxed);
        }
        for (to, from) in self.phases.iter().zip(phases) {
            to.store(from.to_bits(), Ordering::Relaxed);
        }
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(2), Ordering::Release);
    }

    pub fn read_into(&self, out: &mut AudioConstantQSnapshot) -> bool {
        if self.sequence.load(Ordering::Acquire) == 0 {
            return false;
        }
        out.magnitudes.resize(self.magnitudes.len(), 0.0);
        out.phases.resize(self.phases.len(), 0.0);
        for _ in 0..1024 {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            for (to, from) in out.magnitudes.iter_mut().zip(&self.magnitudes) {
                *to = f32::from_bits(from.load(Ordering::Relaxed));
            }
            for (to, from) in out.phases.iter_mut().zip(&self.phases) {
                *to = f32::from_bits(from.load(Ordering::Relaxed));
            }
            let dsp_sample = self.dsp_sample.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                out.dsp_sample = dsp_sample;
                out.sequence = before / 2;
                out.min_hz = self.min_hz;
                out.bands_per_octave = self.bands_per_octave;
                out.sample_rate = self.sample_rate;
                out.window_size = self.window_size;
                return true;
            }
        }
        false
    }
}

struct Kernel(Box<[[f32; 2]]>);

pub struct ConstantQAnalyzer {
    recording: crate::AnalysisRecording,
    shared: Arc<ConstantQShared>,
    kernels: Box<[Kernel]>,
    ring: Box<[f32]>,
    head: usize,
    hop: usize,
    since_hop: usize,
    magnitudes: Box<[f32]>,
    phases: Box<[f32]>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

pub(crate) struct ConstantQShape {
    windows: [(f64, usize); MAX_BANDS],
    total: usize,
}

impl AudioConstantQOptions {
    pub(crate) fn shape(&self, sample_rate: u32) -> Result<ConstantQShape, AudioError> {
        let options = self;
        let invalid = |reason| AudioError::InvalidParameter {
            name: "constant_q",
            reason,
        };
        if sample_rate == 0
            || !options.min_hz.is_finite()
            || options.min_hz <= 0.0
            || !(1..=MAX_BANDS).contains(&options.bands)
            || !(1..=96).contains(&options.bands_per_octave)
            || !(1..=MAX_WINDOW).contains(&options.hop_size)
        {
            return Err(invalid(
                "requires positive finite min_hz, 1..=256 bands, 1..=96 bands per octave, and 1..=65536 hop frames",
            ));
        }
        let q = 1.0 / (2.0_f64.powf(1.0 / options.bands_per_octave as f64) - 1.0);
        let mut shape = [(0.0, 0); MAX_BANDS];
        let mut total = 0;
        for (band, shape) in shape[..options.bands].iter_mut().enumerate() {
            let hz = f64::from(options.min_hz) * 2.0_f64.powf(band as f64 / options.bands_per_octave as f64);
            if hz >= f64::from(sample_rate) * 0.5 {
                return Err(invalid("every band center must be below Nyquist"));
            }
            let frames = (q * f64::from(sample_rate) / hz).ceil() as usize;
            if !(2..=MAX_WINDOW).contains(&frames) {
                return Err(invalid("each band must fit a 2..=65536 frame window"));
            }
            total += frames;
            if total > MAX_COEFFICIENTS {
                return Err(invalid("combined analysis windows exceed 1048576 coefficients"));
            }
            *shape = (hz, frames);
        }
        Ok(ConstantQShape { windows: shape, total })
    }
}

impl ValidateAt<u32> for AudioConstantQOptions {
    type Output = ();

    fn validate_at(&self, sample_rate: u32) -> Result<Self::Output, AudioError> {
        self.shape(sample_rate).map(|_| ())
    }
}

impl ConstantQAnalyzer {
    pub fn new(
        options: &AudioConstantQOptions,
        sample_rate: u32,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        let ConstantQShape { windows: shape, total } = options.shape(sample_rate)?;
        let window_size = shape[0].1;
        let reservation = crate::memory::AnalysisReservation::new(
            memory,
            size_of::<Self>()
                + total * size_of::<[f32; 2]>()
                + options.bands * size_of::<Kernel>()
                + (window_size + 2 * options.bands) * size_of::<f32>(),
            size_of::<ConstantQShared>() + 2 * options.bands * size_of::<AtomicU32>(),
        )?;
        let kernels = shape[..options.bands]
            .iter()
            .copied()
            .map(|(hz, frames)| {
                let sum: f32 = (0..frames).map(|i| options.window.weight(i, frames)).sum();
                Kernel(
                    (0..frames)
                        .map(|i| {
                            let gain = 2.0 * options.window.weight(i, frames) / sum;
                            let angle =
                                -std::f64::consts::TAU * hz * (i as f64 - (frames - 1) as f64) / f64::from(sample_rate);
                            let (sin, cos) = angle.sin_cos();
                            [gain * cos as f32, gain * sin as f32]
                        })
                        .collect(),
                )
            })
            .collect();
        Ok(Self {
            shared: Arc::new(ConstantQShared::new(
                options,
                sample_rate,
                window_size,
                reservation.shared,
            )),
            recording: crate::AnalysisRecording::new(crate::RecordedAnalysisDefinition::ConstantQ {
                options: options.clone(),
                sample_rate,
            }),
            kernels,
            ring: vec![0.0; window_size].into_boxed_slice(),
            head: 0,
            hop: options.hop_size,
            since_hop: 0,
            magnitudes: vec![0.0; options.bands].into_boxed_slice(),
            phases: vec![0.0; options.bands].into_boxed_slice(),
            _reservation: reservation.analyzer,
        })
    }

    pub fn shared(&self) -> Arc<ConstantQShared> {
        Arc::clone(&self.shared)
    }

    pub(super) fn finish_offline(&mut self, end: u64) {
        if self.since_hop != 0 {
            self.since_hop = 0;
            self.publish(end);
        }
    }

    fn publish(&mut self, dsp_sample: u64) {
        for (band, kernel) in self.kernels.iter().enumerate() {
            let start = (self.head + self.ring.len() - kernel.0.len()) % self.ring.len();
            let samples = self.ring[start..].iter().chain(&self.ring[..start]);
            let (mut real, mut imaginary) = (0.0_f64, 0.0_f64);
            for (sample, coefficient) in samples.zip(&kernel.0) {
                real += f64::from(*sample) * f64::from(coefficient[0]);
                imaginary += f64::from(*sample) * f64::from(coefficient[1]);
            }
            self.magnitudes[band] = real.hypot(imaginary) as f32;
            self.phases[band] = if real == 0.0 && imaginary == 0.0 {
                0.0
            } else {
                imaginary.atan2(real) as f32
            };
        }
        self.shared.publish(&self.magnitudes, &self.phases, dsp_sample);
    }
}

impl AudioAnalyzer for ConstantQAnalyzer {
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
        debug_assert_eq!(sample_rate, self.shared.sample_rate);
        if sample_rate != self.shared.sample_rate {
            return;
        }
        self.recording
            .observe(samples.len(), channels, sample_rate, start_sample, false);
        for (index, frame) in samples.chunks_exact(channels.max(1)).enumerate() {
            self.ring[self.head] = frame.iter().sum::<f32>() / frame.len() as f32;
            self.head = (self.head + 1) % self.ring.len();
            self.since_hop += 1;
            if self.since_hop == self.hop {
                self.since_hop = 0;
                self.publish(start_sample.saturating_add(index as u64 + 1));
            }
        }
    }

    fn reset(&mut self) {
        self.recording.used();
        self.ring.fill(0.0);
        self.head = 0;
        self.since_hop = 0;
    }
    fn name(&self) -> &'static str {
        "constant_q"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.recording)
    }
}

#[cfg(test)]
#[path = "tests/constant_q.rs"]
mod tests;
