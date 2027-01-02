//! Causal spectral-flux peak picking. One hop of lookahead selects local
//! maxima; event timestamps refer to the center of the selected FFT window.
//! Candidates whose window RMS fell more than 1% are rejected to suppress
//! note endings. Channels are averaged before analysis.

#[cfg(feature = "test-support")]
pub mod detect;
#[cfg(not(feature = "test-support"))]
mod detect;
#[cfg(feature = "test-support")]
pub mod shared;
#[cfg(not(feature = "test-support"))]
mod shared;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

use acacia_audio_core::engine::ValidateAt;
use detect::Detector;

pub use shared::OnsetShared;

use std::sync::Arc;
use std::sync::atomic::Ordering;

use crate::AudioAnalyzer;
use crate::{AudioSpectrumOptions, AudioSpectrumWindow, SpectrumAnalyzer};
use acacia_audio_core::AudioError;

#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
#[non_exhaustive]
pub struct AudioOnsetOptions {
    pub window_size: usize,
    pub hop_size: usize,
    /// Threshold is the preceding flux mean plus this many standard deviations.
    pub sensitivity: f32,
    /// Duration of flux history used for the adaptive threshold.
    pub history_ms: f32,
    pub min_interval_ms: f32,
    /// Windows below this RMS level in dBFS cannot produce an onset.
    pub silence_db: f32,
    /// Bounded event queue. Overflow drops new events and increments a counter.
    pub event_capacity: usize,
}

impl AudioOnsetOptions {
    /// Replaces [`Self::window_size`].
    pub fn with_window_size(mut self, window_size: usize) -> Self {
        self.window_size = window_size;
        self
    }

    /// Replaces [`Self::hop_size`].
    pub fn with_hop_size(mut self, hop_size: usize) -> Self {
        self.hop_size = hop_size;
        self
    }

    /// Replaces [`Self::sensitivity`].
    pub fn with_sensitivity(mut self, sensitivity: f32) -> Self {
        self.sensitivity = sensitivity;
        self
    }

    /// Replaces [`Self::history_ms`].
    pub fn with_history_ms(mut self, history_ms: f32) -> Self {
        self.history_ms = history_ms;
        self
    }

    /// Replaces [`Self::min_interval_ms`].
    pub fn with_min_interval_ms(mut self, min_interval_ms: f32) -> Self {
        self.min_interval_ms = min_interval_ms;
        self
    }

    /// Replaces [`Self::silence_db`].
    pub fn with_silence_db(mut self, silence_db: f32) -> Self {
        self.silence_db = silence_db;
        self
    }

    /// Replaces [`Self::event_capacity`].
    pub fn with_event_capacity(mut self, event_capacity: usize) -> Self {
        self.event_capacity = event_capacity;
        self
    }
}

impl Default for AudioOnsetOptions {
    fn default() -> Self {
        Self {
            window_size: 1024,
            hop_size: 256,
            sensitivity: 1.5,
            history_ms: 200.0,
            min_interval_ms: 50.0,
            silence_db: -60.0,
            event_capacity: 64,
        }
    }
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct AudioOnsetEvent {
    /// Center of the detected window, clamped to the analysis start.
    pub dsp_sample: u64,
    /// Positive spectral flux in linear magnitude units, averaged across bins.
    pub strength: f32,
    pub sample_rate: u32,
}

#[derive(Debug, Clone, Copy, Default, PartialEq)]
#[non_exhaustive]
pub struct AudioOnsetSnapshot {
    pub flux: f32,
    pub threshold: f32,
    pub rms: f32,
    pub sample_rate: u32,
    /// Clock just after the newest analyzed window. Events use its center.
    pub dsp_sample: u64,
    pub sequence: u64,
    /// Detected peaks, including events dropped by a full queue. Reset clears it.
    pub onset_count: u64,
    /// Zero before any onset; use onset_count to distinguish an onset at zero.
    pub last_onset_sample: u64,
    pub dropped_events: u64,
}

pub struct OnsetAnalyzer {
    spectrum: SpectrumAnalyzer,
    detector: Detector,
    shared: Arc<OnsetShared>,
    sample_rate: u32,
    next_sample: Option<u64>,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl ValidateAt<u32> for AudioOnsetOptions {
    type Output = (AudioSpectrumOptions, usize);

    fn validate_at(&self, sample_rate: u32) -> Result<Self::Output, AudioError> {
        let options = self;
        let invalid = || AudioError::InvalidParameter {
            name: "onset",
            reason: "requires a positive hop no larger than the FFT window, sensitivity 0..=100, history 1..=10000 ms, interval 0..=10000 ms, silence -160..=0 dBFS, and capacity 1..=4096",
        };
        if options.hop_size == 0
            || options.hop_size > options.window_size
            || !options.sensitivity.is_finite()
            || !(0.0..=100.0).contains(&options.sensitivity)
            || !options.history_ms.is_finite()
            || !(1.0..=10_000.0).contains(&options.history_ms)
            || !options.min_interval_ms.is_finite()
            || !(0.0..=10_000.0).contains(&options.min_interval_ms)
            || !options.silence_db.is_finite()
            || !(-160.0..=0.0).contains(&options.silence_db)
            || !(1..=4096).contains(&options.event_capacity)
        {
            return Err(invalid());
        }
        let spectrum_options = AudioSpectrumOptions {
            window_size: options.window_size,
            hop_size: options.hop_size,
            window: AudioSpectrumWindow::Hann,
            ..Default::default()
        };
        spectrum_options.validate_at(sample_rate)?;
        let history =
            (f64::from(options.history_ms) * f64::from(sample_rate) / 1000.0 / options.hop_size as f64).ceil() as usize;
        if !(1..=4096).contains(&history) {
            return Err(AudioError::InvalidParameter {
                name: "history_ms",
                reason: "onset history must fit 1..=4096 hops",
            });
        }
        Ok((spectrum_options, history))
    }
}

impl OnsetAnalyzer {
    pub fn new(
        options: &AudioOnsetOptions,
        sample_rate: u32,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        Self::with_event_capacity(options, sample_rate, options.event_capacity, memory)
    }

    pub fn with_event_capacity(
        options: &AudioOnsetOptions,
        sample_rate: u32,
        event_capacity: usize,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, AudioError> {
        let (spectrum_options, history) = options.validate_at(sample_rate)?;
        // crossbeam-channel 0.5.17 stores one stamp beside each queued event.
        // This covers its bounded slot array; private channel bookkeeping is separate.
        #[cfg(target_has_atomic = "64")]
        type Stamp = std::sync::atomic::AtomicU64;
        #[cfg(not(target_has_atomic = "64"))]
        type Stamp = std::sync::atomic::AtomicUsize;
        let event_capacity = event_capacity.max(1);
        let shared_bytes = event_capacity
            .checked_mul(size_of::<(Stamp, AudioOnsetEvent)>())
            .and_then(|bytes| bytes.checked_add(size_of::<OnsetShared>()))
            .ok_or(AudioError::InvalidParameter {
                name: "onset memory",
                reason: "event storage capacity overflows",
            })?;
        let reservation = crate::memory::AnalysisReservation::new(
            memory,
            size_of::<Self>() - size_of::<SpectrumAnalyzer>()
                + (options.window_size / 2 + 1 + history) * size_of::<f32>(),
            shared_bytes,
        )?;
        let spectrum = SpectrumAnalyzer::new(&spectrum_options, sample_rate, memory)?;
        let (sender, receiver) = crossbeam_channel::bounded(event_capacity);
        let shared = Arc::new(OnsetShared::new(receiver, reservation.shared));
        Ok(Self {
            spectrum,
            detector: Detector::new(options, sample_rate, history, sender, Arc::clone(&shared)),
            shared,
            sample_rate,
            next_sample: None,
            _reservation: reservation.analyzer,
        })
    }

    pub fn shared(&self) -> Arc<OnsetShared> {
        Arc::clone(&self.shared)
    }

    pub(super) fn finish_offline(&mut self, end: u64) {
        let detector = &mut self.detector;
        self.spectrum
            .finish_offline(self.sample_rate, end, |magnitudes, rms, end| {
                detector.push(magnitudes, rms, end)
            });
        self.detector.finish();
    }
}

impl AudioAnalyzer for OnsetAnalyzer {
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        // Prepared windows/history are tied to the mixer format. The mixer
        // keeps this rate stable across hardware device changes.
        if channels == 0 || sample_rate != self.sample_rate {
            return;
        }
        let reset = self.shared.reset.swap(false, Ordering::AcqRel);
        let reset = self
            .detector
            .recording
            .observe(samples.len(), channels, sample_rate, start_sample, reset);
        if reset || self.next_sample.is_some_and(|sample| sample != start_sample) {
            self.next_sample = Some(start_sample);
            self.reset();
        }
        if self.next_sample.is_none() {
            self.detector.set_start(start_sample);
        }
        let detector = &mut self.detector;
        self.spectrum
            .analyze_with(samples, channels, sample_rate, start_sample, |magnitudes, rms, end| {
                detector.push(magnitudes, rms, end)
            });
        self.next_sample = Some(start_sample.saturating_add((samples.len() / channels) as u64));
    }

    fn reset(&mut self) {
        self.detector.recording.used();
        self.spectrum.reset();
        self.detector.reset(self.next_sample.unwrap_or(0));
        self.next_sample = None;
    }

    fn name(&self) -> &'static str {
        "Onset"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.detector.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.detector.recording)
    }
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
}

#[cfg(test)]
#[path = "tests/onset.rs"]
mod tests;
