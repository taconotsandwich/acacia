//! A spectrum tap: the magnitude of every frequency bin of a bus's output,
//! refreshed every hop. The channels are averaged into one signal before
//! the transform.

use acacia_audio_core::engine::ValidateAt;
use std::f32::consts::PI;
use std::sync::Arc;
use std::sync::atomic::{AtomicU32, AtomicU64, Ordering, fence};

use realfft::{RealFftPlanner, RealToComplex, num_complex::Complex};

use crate::AudioAnalyzer;
use acacia_audio_core::AudioError;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

/// The shortest window a tap accepts.
pub const MIN_SPECTRUM_WINDOW: usize = 128;
/// The longest window a tap accepts.
pub const MAX_SPECTRUM_WINDOW: usize = 16_384;

/// Reads that find the writer mid-publication before `read_into` gives up.
const MAX_READ_RETRIES: usize = 1024;

/// The taper applied to a window before its transform. A taper trades the
/// exact reading of a tone centered on a bin for less leakage from tones
/// between bins.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub enum AudioSpectrumWindow {
    /// The usual choice for a live display.
    #[default]
    Hann,
    /// No taper: exact for tones centered on a bin, leaky otherwise.
    Rectangular,
    Hamming,
    /// Three-term Blackman window.
    Blackman,
    /// Periodic triangular window with nonzero endpoints.
    Triangle,
    /// Four-term minimum-sidelobe Blackman-Harris window.
    BlackmanHarris,
}

impl AudioSpectrumWindow {
    pub(super) fn weight(self, index: usize, size: usize) -> f32 {
        let phase = 2.0 * PI * index as f32 / size as f32;
        match self {
            Self::Rectangular => 1.0,
            Self::Hann => 0.5 - 0.5 * phase.cos(),
            Self::Hamming => 0.54 - 0.46 * phase.cos(),
            Self::Blackman => 0.42 - 0.5 * phase.cos() + 0.08 * (2.0 * phase).cos(),
            Self::Triangle => 1.0 - (index as f32 - size as f32 * 0.5).abs() / (size as f32 * 0.5 + 1.0),
            Self::BlackmanHarris => {
                0.35875 - 0.48829 * phase.cos() + 0.14128 * (2.0 * phase).cos() - 0.01168 * (3.0 * phase).cos()
            }
        }
    }
}

/// How a spectrum tap analyzes.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioSpectrumOptions {
    /// Samples per analysis, a power of two in 128..=16384. A longer window
    /// tells nearby frequencies apart; a shorter one follows changes sooner.
    pub window_size: usize,
    pub window: AudioSpectrumWindow,
    /// Samples between analyses, at most the window; 0 takes half the
    /// window.
    pub hop_size: usize,
    /// Include bins whose centers are at or above this frequency.
    pub min_hz: f32,
    /// Include bins whose centers are at or below this frequency; None uses
    /// Nyquist. The range must contain at least one bin at the mixer rate.
    pub max_hz: Option<f32>,
}

impl AudioSpectrumOptions {
    /// Replaces [`Self::window_size`].
    pub fn with_window_size(mut self, window_size: usize) -> Self {
        self.window_size = window_size;
        self
    }

    /// Replaces [`Self::window`].
    pub fn with_window(mut self, window: AudioSpectrumWindow) -> Self {
        self.window = window;
        self
    }

    /// Replaces [`Self::hop_size`].
    pub fn with_hop_size(mut self, hop_size: usize) -> Self {
        self.hop_size = hop_size;
        self
    }

    /// Replaces [`Self::min_hz`].
    pub fn with_min_hz(mut self, min_hz: f32) -> Self {
        self.min_hz = min_hz;
        self
    }

    /// Replaces [`Self::max_hz`].
    pub fn with_max_hz(mut self, max_hz: f32) -> Self {
        self.max_hz = Some(max_hz);
        self
    }
}

impl Default for AudioSpectrumOptions {
    fn default() -> Self {
        Self {
            window_size: 2048,
            window: AudioSpectrumWindow::Hann,
            hop_size: 0,
            min_hz: 0.0,
            max_hz: None,
        }
    }
}

impl ValidateAt<u32> for AudioSpectrumOptions {
    type Output = (usize, std::ops::Range<usize>);

    /// The hop the options mean, once they check out.
    fn validate_at(&self, sample_rate: u32) -> Result<Self::Output, AudioError> {
        let window_range = MIN_SPECTRUM_WINDOW..=MAX_SPECTRUM_WINDOW;
        if !self.window_size.is_power_of_two() || !window_range.contains(&self.window_size) {
            return Err(AudioError::InvalidParameter {
                name: "window_size",
                reason: "must be a power of two in 128..=16384",
            });
        }
        if self.hop_size > self.window_size {
            return Err(AudioError::InvalidParameter {
                name: "hop_size",
                reason: "must be at most the window size",
            });
        }
        let nyquist = sample_rate as f32 * 0.5;
        let max_hz = self.max_hz.unwrap_or(nyquist);
        if sample_rate == 0
            || !self.min_hz.is_finite()
            || !max_hz.is_finite()
            || self.min_hz < 0.0
            || max_hz < self.min_hz
            || max_hz > nyquist
        {
            return Err(AudioError::InvalidParameter {
                name: "frequency_range",
                reason: "must be finite and within 0..=Nyquist, with min <= max",
            });
        }
        let width = sample_rate as f32 / self.window_size as f32;
        let first = (self.min_hz / width).ceil() as usize;
        let end = ((max_hz / width).floor() as usize + 1).min(self.window_size / 2 + 1);
        if first >= end {
            return Err(AudioError::InvalidParameter {
                name: "frequency_range",
                reason: "must include at least one FFT bin center",
            });
        }
        let hop = if self.hop_size == 0 {
            self.window_size / 2
        } else {
            self.hop_size
        };
        Ok((hop, first..end))
    }
}

/// One analysis, as the game reads it.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AudioSpectrumSnapshot {
    /// Linear magnitudes for the selected bin range. A full-scale sine
    /// centered on a bin reads 1.0 there.
    pub magnitudes: Vec<f32>,
    /// Phase in radians (-PI..=PI), relative to the oldest sample in the
    /// window, with the same indices as magnitudes. Zero for a zero-valued bin.
    pub phases: Vec<f32>,
    /// Index of the first selected bin in the full DC-to-Nyquist transform.
    pub first_bin: usize,
    /// The rate the analyzed audio ran at.
    pub sample_rate: u32,
    pub window_size: usize,
    /// The output DSP clock just past the last sample analyzed.
    pub dsp_sample: u64,
    /// Analyses completed since the tap started; the same value as last
    /// time means nothing new.
    pub sequence: u64,
    /// The RMS level of the analyzed window, before the taper.
    pub rms: f32,
}

impl AudioSpectrumSnapshot {
    /// Replaces [`Self::magnitudes`].
    pub fn with_magnitudes(mut self, magnitudes: Vec<f32>) -> Self {
        self.magnitudes = magnitudes;
        self
    }

    /// Replaces [`Self::phases`].
    pub fn with_phases(mut self, phases: Vec<f32>) -> Self {
        self.phases = phases;
        self
    }

    /// Replaces [`Self::first_bin`].
    pub fn with_first_bin(mut self, first_bin: usize) -> Self {
        self.first_bin = first_bin;
        self
    }

    /// Replaces [`Self::sample_rate`].
    pub fn with_sample_rate(mut self, sample_rate: u32) -> Self {
        self.sample_rate = sample_rate;
        self
    }

    /// Replaces [`Self::window_size`].
    pub fn with_window_size(mut self, window_size: usize) -> Self {
        self.window_size = window_size;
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

    /// Replaces [`Self::rms`].
    pub fn with_rms(mut self, rms: f32) -> Self {
        self.rms = rms;
        self
    }
}

impl AudioSpectrumSnapshot {
    /// Hz between neighboring bins.
    pub fn bin_width_hz(&self) -> f32 {
        if self.window_size == 0 {
            0.0
        } else {
            self.sample_rate as f32 / self.window_size as f32
        }
    }

    /// The frequency at the center of `bin`.
    pub fn bin_hz(&self, bin: usize) -> f32 {
        (self.first_bin as f32 + bin as f32) * self.bin_width_hz()
    }

    /// The loudest bin as (Hz, magnitude); `None` for an empty snapshot.
    pub fn peak(&self) -> Option<(f32, f32)> {
        let mut best: Option<(usize, f32)> = None;
        for (bin, &magnitude) in self.magnitudes.iter().enumerate() {
            if best.is_none_or(|(_, top)| magnitude > top) {
                best = Some((bin, magnitude));
            }
        }
        best.map(|(bin, magnitude)| (self.bin_hz(bin), magnitude))
    }

    /// The magnitude of the bin nearest `hz`; zero outside the range.
    pub fn magnitude_at(&self, hz: f32) -> f32 {
        let width = self.bin_width_hz();
        if width <= 0.0 || !hz.is_finite() || hz < 0.0 {
            return 0.0;
        }
        let Some(bin) = ((hz / width).round() as usize).checked_sub(self.first_bin) else {
            return 0.0;
        };
        self.magnitudes.get(bin).copied().unwrap_or(0.0)
    }

    /// The magnitude-weighted mean frequency; zero for silence.
    pub fn centroid_hz(&self) -> f32 {
        let total: f32 = self.magnitudes.iter().sum();
        if total <= 0.0 {
            return 0.0;
        }
        let weighted: f32 = self
            .magnitudes
            .iter()
            .enumerate()
            .map(|(bin, magnitude)| self.bin_hz(bin) * magnitude)
            .sum();
        weighted / total
    }
}

/// The latest analysis, written by the render thread and read by the game.
/// A sequence lock keeps a reader from mixing the bins of two analyses:
/// the sequence is odd while the writer is inside, and a reader that finds
/// it changed retries.
#[derive(Debug)]
pub struct SpectrumShared {
    sequence: AtomicU64,
    dsp_sample: AtomicU64,
    sample_rate: AtomicU32,
    rms: AtomicU32,
    window_size: usize,
    bins: Box<[AtomicU32]>,
    phases: Box<[AtomicU32]>,
    first_bin: usize,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl SpectrumShared {
    pub fn new(
        window_size: usize,
        range: std::ops::Range<usize>,
        reservation: Option<acacia_audio_core::memory::MemoryReservation>,
    ) -> Self {
        Self {
            sequence: AtomicU64::new(0),
            dsp_sample: AtomicU64::new(0),
            sample_rate: AtomicU32::new(0),
            rms: AtomicU32::new(0),
            window_size,
            first_bin: range.start,
            bins: (0..range.len()).map(|_| AtomicU32::new(0)).collect(),
            phases: (0..range.len()).map(|_| AtomicU32::new(0)).collect(),
            _reservation: reservation,
        }
    }

    /// Store one analysis. Only the render thread calls this.
    pub fn publish(&self, magnitudes: &[f32], phases: &[f32], sample_rate: u32, dsp_sample: u64, rms: f32) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (bin, magnitude) in self.bins.iter().zip(magnitudes) {
            bin.store(magnitude.to_bits(), Ordering::Relaxed);
        }
        for (bin, phase) in self.phases.iter().zip(phases) {
            bin.store(phase.to_bits(), Ordering::Relaxed);
        }
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.rms.store(rms.to_bits(), Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(2), Ordering::Release);
    }

    /// Copy the latest analysis into `out`. False, with `out` untouched,
    /// while nothing has been published; false with `out` half written
    /// when the writer kept overtaking the read.
    pub fn read_into(&self, out: &mut AudioSpectrumSnapshot) -> bool {
        if self.sequence.load(Ordering::Acquire) == 0 {
            return false;
        }
        out.magnitudes.resize(self.bins.len(), 0.0);
        out.phases.resize(self.bins.len(), 0.0);
        for _ in 0..MAX_READ_RETRIES {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            for (magnitude, bin) in out.magnitudes.iter_mut().zip(&self.bins) {
                *magnitude = f32::from_bits(bin.load(Ordering::Relaxed));
            }
            for (phase, bin) in out.phases.iter_mut().zip(&self.phases) {
                *phase = f32::from_bits(bin.load(Ordering::Relaxed));
            }
            let sample_rate = self.sample_rate.load(Ordering::Relaxed);
            let dsp_sample = self.dsp_sample.load(Ordering::Relaxed);
            let rms = f32::from_bits(self.rms.load(Ordering::Relaxed));
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                out.sample_rate = sample_rate;
                out.window_size = self.window_size;
                out.first_bin = self.first_bin;
                out.dsp_sample = dsp_sample;
                out.sequence = before / 2;
                out.rms = rms;
                return true;
            }
        }
        false
    }
}

/// The render-thread half of a spectrum tap.
pub struct SpectrumAnalyzer {
    recording: crate::AnalysisRecording,
    shared: Arc<SpectrumShared>,
    weights: Box<[f32]>,
    /// Turns a bin's transform into the amplitude of a sine centered there.
    scale: f32,
    hop: usize,
    /// The newest `window_size` mono samples, the oldest at `head`.
    ring: Box<[f32]>,
    head: usize,
    since_hop: usize,
    fft: Arc<dyn RealToComplex<f32>>,
    time: Box<[f32]>,
    spectrum: Box<[Complex<f32>]>,
    scratch: Box<[Complex<f32>]>,
    magnitudes: Box<[f32]>,
    phases: Box<[f32]>,
    range: std::ops::Range<usize>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl SpectrumAnalyzer {
    pub fn new(
        options: &AudioSpectrumOptions,
        sample_rate: u32,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        let (hop, range) = options.validate_at(sample_rate)?;
        let size = options.window_size;
        let private = size_of::<Self>()
            + (3 * size + 2 * range.len()) * size_of::<f32>()
            + (size / 2 + 1) * size_of::<Complex<f32>>()
            + acacia_audio_core::memory::fft::plan_storage_bytes(size, 1)?;
        let shared = size_of::<SpectrumShared>() + 2 * range.len() * size_of::<AtomicU32>();
        let mut reservation = crate::memory::AnalysisReservation::new(memory, private, shared)?;
        // The plan is admitted above before construction. Execution scratch
        // depends on the selected implementation and is admitted before allocation.
        let fft = RealFftPlanner::<f32>::new().plan_fft_forward(size);
        let scratch = fft
            .get_scratch_len()
            .checked_mul(size_of::<Complex<f32>>())
            .and_then(|scratch| private.checked_add(scratch))
            .ok_or(AudioError::InvalidParameter {
                name: "spectrum memory",
                reason: "FFT scratch capacity overflows",
            })?;
        reservation.grow_analyzer(scratch)?;
        let weights: Box<[f32]> = (0..size).map(|index| options.window.weight(index, size)).collect();
        let weight_sum: f32 = weights.iter().sum();
        let spectrum = fft.make_output_vec().into_boxed_slice();
        Ok(Self {
            shared: Arc::new(SpectrumShared::new(size, range.clone(), reservation.shared)),
            recording: crate::AnalysisRecording::new(crate::RecordedAnalysisDefinition::Spectrum {
                options: options.clone(),
                sample_rate,
            }),
            weights,
            scale: 2.0 / weight_sum,
            hop,
            ring: vec![0.0; size].into_boxed_slice(),
            head: 0,
            since_hop: 0,
            scratch: vec![Complex::default(); fft.get_scratch_len()].into_boxed_slice(),
            time: fft.make_input_vec().into_boxed_slice(),
            magnitudes: vec![0.0; range.len()].into_boxed_slice(),
            phases: vec![0.0; range.len()].into_boxed_slice(),
            range,
            spectrum,
            fft,
            _reservation: reservation.analyzer,
        })
    }

    pub fn shared(&self) -> Arc<SpectrumShared> {
        Arc::clone(&self.shared)
    }

    pub(super) fn finish_offline(&mut self, rate: u32, end: u64, mut observe: impl FnMut(&[f32], f32, u64)) {
        if self.since_hop != 0 {
            self.since_hop = 0;
            let rms = self.analyze_window(rate, end);
            observe(&self.magnitudes, rms, end);
        }
    }

    /// Transform the window that ends now and publish it.
    fn analyze_window(&mut self, sample_rate: u32, dsp_sample: u64) -> f32 {
        let size = self.ring.len();
        let mut squares = 0.0_f64;
        for (index, (time, weight)) in self.time.iter_mut().zip(&self.weights).enumerate() {
            let sample = self.ring[(self.head + index) % size];
            squares += f64::from(sample).powi(2);
            *time = sample * weight;
        }
        self.fft
            .process_with_scratch(&mut self.time, &mut self.spectrum, &mut self.scratch)
            .expect("spectrum buffers match the FFT plan");
        let last = self.spectrum.len() - 1;
        for (index, bin) in self.range.clone().enumerate() {
            let value = self.spectrum[bin];
            let edge = if bin == 0 || bin == last { 0.5 } else { 1.0 };
            self.magnitudes[index] = value.norm() * self.scale * edge;
            self.phases[index] = if value.norm_sqr() == 0.0 { 0.0 } else { value.arg() };
        }
        let rms = (squares / size as f64).sqrt() as f32;
        self.shared
            .publish(&self.magnitudes, &self.phases, sample_rate, dsp_sample, rms);
        rms
    }

    /// Observe every hop, including when a callback contains several windows.
    /// The slices borrow prepared storage and must not escape the callback.
    pub(super) fn analyze_with(
        &mut self,
        samples: &[f32],
        channels: usize,
        sample_rate: u32,
        start_sample: u64,
        mut observe: impl FnMut(&[f32], f32, u64),
    ) {
        let channels = channels.max(1);
        self.recording
            .observe(samples.len(), channels, sample_rate, start_sample, false);
        let size = self.ring.len();
        for (frame_index, frame) in samples.chunks_exact(channels).enumerate() {
            self.ring[self.head] = frame.iter().sum::<f32>() / channels as f32;
            self.head = (self.head + 1) % size;
            self.since_hop += 1;
            if self.since_hop == self.hop {
                self.since_hop = 0;
                let end = start_sample.saturating_add(frame_index as u64 + 1);
                let rms = self.analyze_window(sample_rate, end);
                observe(&self.magnitudes, rms, end);
            }
        }
    }
}

impl AudioAnalyzer for SpectrumAnalyzer {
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
        self.analyze_with(samples, channels, sample_rate, start_sample, |_, _, _| {});
    }

    fn reset(&mut self) {
        self.recording.used();
        self.ring.fill(0.0);
        self.head = 0;
        self.since_hop = 0;
    }

    fn name(&self) -> &'static str {
        "spectrum"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.recording)
    }
}

#[cfg(test)]
#[path = "tests/spectrum.rs"]
mod tests;
