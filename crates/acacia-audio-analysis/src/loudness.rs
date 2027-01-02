//! A loudness tap after ITU-R BS.1770-4. Every channel passes through the
//! K-weighting, the weighted powers of 100 ms blocks make the momentary
//! (400 ms), short-term (3 s) and gated integrated readings, and an
//! oversampling peak detector reads the true peak.

#[cfg(feature = "test-support")]
pub mod filter;
#[cfg(not(feature = "test-support"))]
pub(super) mod filter;
#[cfg(feature = "test-support")]
pub mod histogram;
#[cfg(not(feature = "test-support"))]
mod histogram;
#[cfg(feature = "test-support")]
pub mod integrate;
#[cfg(not(feature = "test-support"))]
mod integrate;
#[cfg(feature = "test-support")]
pub mod snapshot;
#[cfg(not(feature = "test-support"))]
mod snapshot;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

use crate::AudioAnalyzer;
use filter::{KState, KWeighting, PeakHistory, TruePeak};
use histogram::BINS;
use integrate::{Integrator, Readings};

/// Maximum width of a prepared speaker layout.
const MAX_CHANNELS: usize = acacia_audio_core::MAX_AUDIO_CHANNELS;
/// Reads that find the writer mid-publication before `read` gives up.
const MAX_READ_RETRIES: usize = 1024;
const BLOCKS_PER_SECOND: u32 = 10;

/// The loudness of a bus, as the game reads it. Levels are in LUFS, dB
/// relative to full scale after K-weighting; minus infinity means nothing
/// loud enough to measure has been heard.
#[derive(Debug, Clone, Copy, PartialEq)]
#[non_exhaustive]
pub struct AudioLoudnessSnapshot {
    /// The last 400 ms.
    pub momentary_lufs: f32,
    /// The last 3 s.
    pub short_term_lufs: f32,
    /// Everything since the tap started or was reset, gated as BS.1770
    /// gates: silence and passages 10 LU under the rest do not count.
    pub integrated_lufs: f32,
    /// The loudest 400 ms since the start.
    pub max_momentary_lufs: f32,
    /// The loudest 3 s since the start.
    pub max_short_term_lufs: f32,
    /// The highest peak since the start, between samples too, in dB
    /// relative to full scale.
    pub true_peak_dbtp: f32,
    /// EBU Tech 3342 gated short-term 95th minus 10th percentile, in LU.
    /// Zero until the distribution contains a measurement.
    pub loudness_range_lu: f32,
    /// Gated short-term percentile, quantized to 0.1 LU; negative infinity
    /// until a full 3-second window passes the absolute gate.
    pub percentile_10_lufs: f32,
    pub percentile_95_lufs: f32,
    /// The rate the measured audio ran at.
    pub sample_rate: u32,
    /// The output DSP clock just past the last sample measured.
    pub dsp_sample: u64,
    /// Publications since the tap started, one per 100 ms block and one
    /// per reset; the same value as last time means nothing new.
    pub sequence: u64,
}

impl AudioLoudnessSnapshot {
    /// Replaces [`Self::momentary_lufs`].
    pub fn with_momentary_lufs(mut self, momentary_lufs: f32) -> Self {
        self.momentary_lufs = momentary_lufs;
        self
    }

    /// Replaces [`Self::short_term_lufs`].
    pub fn with_short_term_lufs(mut self, short_term_lufs: f32) -> Self {
        self.short_term_lufs = short_term_lufs;
        self
    }

    /// Replaces [`Self::integrated_lufs`].
    pub fn with_integrated_lufs(mut self, integrated_lufs: f32) -> Self {
        self.integrated_lufs = integrated_lufs;
        self
    }

    /// Replaces [`Self::max_momentary_lufs`].
    pub fn with_max_momentary_lufs(mut self, max_momentary_lufs: f32) -> Self {
        self.max_momentary_lufs = max_momentary_lufs;
        self
    }

    /// Replaces [`Self::max_short_term_lufs`].
    pub fn with_max_short_term_lufs(mut self, max_short_term_lufs: f32) -> Self {
        self.max_short_term_lufs = max_short_term_lufs;
        self
    }

    /// Replaces [`Self::true_peak_dbtp`].
    pub fn with_true_peak_dbtp(mut self, true_peak_dbtp: f32) -> Self {
        self.true_peak_dbtp = true_peak_dbtp;
        self
    }

    /// Replaces [`Self::loudness_range_lu`].
    pub fn with_loudness_range_lu(mut self, loudness_range_lu: f32) -> Self {
        self.loudness_range_lu = loudness_range_lu;
        self
    }

    /// Replaces [`Self::percentile_10_lufs`].
    pub fn with_percentile_10_lufs(mut self, percentile_10_lufs: f32) -> Self {
        self.percentile_10_lufs = percentile_10_lufs;
        self
    }

    /// Replaces [`Self::percentile_95_lufs`].
    pub fn with_percentile_95_lufs(mut self, percentile_95_lufs: f32) -> Self {
        self.percentile_95_lufs = percentile_95_lufs;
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

impl Default for AudioLoudnessSnapshot {
    fn default() -> Self {
        Self {
            momentary_lufs: f32::NEG_INFINITY,
            short_term_lufs: f32::NEG_INFINITY,
            integrated_lufs: f32::NEG_INFINITY,
            max_momentary_lufs: f32::NEG_INFINITY,
            max_short_term_lufs: f32::NEG_INFINITY,
            true_peak_dbtp: f32::NEG_INFINITY,
            loudness_range_lu: 0.0,
            percentile_10_lufs: f32::NEG_INFINITY,
            percentile_95_lufs: f32::NEG_INFINITY,
            sample_rate: 0,
            dsp_sample: 0,
            sequence: 0,
        }
    }
}

/// Distribution of 3-second short-term windows measured every 100 ms.
/// Counts include windows above -70 LUFS before the relative gate. The last
/// bin also includes levels above the finite histogram range.
#[derive(Debug, Clone, Default, PartialEq)]
#[non_exhaustive]
pub struct AudioLoudnessHistogram {
    pub snapshot: AudioLoudnessSnapshot,
    pub counts: Vec<u64>,
}

impl AudioLoudnessHistogram {
    pub const MIN_LUFS: f32 = histogram::MIN_LUFS;
    pub const BIN_WIDTH_LU: f32 = histogram::BIN_WIDTH_LU;
    pub const BIN_COUNT: usize = BINS;
    pub fn bin_lufs(&self, bin: usize) -> f32 {
        Self::MIN_LUFS + (bin as f32 + 0.5) * Self::BIN_WIDTH_LU
    }
}

/// The latest reading, written by the render thread and read by the game
/// under the same sequence lock the spectrum tap uses, plus the game's
/// request to start over.
#[derive(Debug)]
pub struct LoudnessShared {
    sequence: AtomicU64,
    dsp_sample: AtomicU64,
    sample_rate: AtomicU32,
    levels: [AtomicU32; 9],
    histogram: [AtomicU64; BINS],
    reset_requested: AtomicBool,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl Default for LoudnessShared {
    fn default() -> Self {
        Self {
            sequence: AtomicU64::new(0),
            dsp_sample: AtomicU64::new(0),
            sample_rate: AtomicU32::new(0),
            levels: std::array::from_fn(|_| AtomicU32::new(0)),
            histogram: std::array::from_fn(|_| AtomicU64::new(0)),
            reset_requested: AtomicBool::new(false),
            _reservation: None,
        }
    }
}

impl LoudnessShared {
    /// Store one reading and its histogram in one publication. Only the
    /// render thread calls this.
    pub fn publish(&self, levels: &[f32; 9], histogram: &[u64; BINS], sample_rate: u32, dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (slot, level) in self.levels.iter().zip(levels) {
            slot.store(level.to_bits(), Ordering::Relaxed);
        }
        for (slot, count) in self.histogram.iter().zip(histogram) {
            slot.store(*count, Ordering::Relaxed);
        }
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence.store(sequence.wrapping_add(2), Ordering::Release);
    }

    /// The latest reading; `None` while nothing has been published or
    /// when the writer kept overtaking the read.
    pub fn read(&self) -> Option<AudioLoudnessSnapshot> {
        if self.sequence.load(Ordering::Acquire) == 0 {
            return None;
        }
        for _ in 0..MAX_READ_RETRIES {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let snapshot = self.copy_snapshot(before);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return Some(snapshot);
            }
        }
        None
    }

    fn copy_snapshot(&self, sequence: u64) -> AudioLoudnessSnapshot {
        let levels = self
            .levels
            .each_ref()
            .map(|value| f32::from_bits(value.load(Ordering::Relaxed)));
        AudioLoudnessSnapshot {
            momentary_lufs: levels[0],
            short_term_lufs: levels[1],
            integrated_lufs: levels[2],
            max_momentary_lufs: levels[3],
            max_short_term_lufs: levels[4],
            true_peak_dbtp: levels[5],
            loudness_range_lu: levels[6],
            percentile_10_lufs: levels[7],
            percentile_95_lufs: levels[8],
            sample_rate: self.sample_rate.load(Ordering::Relaxed),
            dsp_sample: self.dsp_sample.load(Ordering::Relaxed),
            sequence: sequence / 2,
        }
    }

    pub fn read_histogram(&self, out: &mut AudioLoudnessHistogram) -> bool {
        if self.sequence.load(Ordering::Acquire) == 0 {
            return false;
        }
        out.counts.resize(BINS, 0);
        for _ in 0..MAX_READ_RETRIES {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 != 0 {
                std::hint::spin_loop();
                continue;
            }
            let snapshot = self.copy_snapshot(before);
            for (count, slot) in out.counts.iter_mut().zip(&self.histogram) {
                *count = slot.load(Ordering::Relaxed);
            }
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                out.snapshot = snapshot;
                return true;
            }
        }
        false
    }

    /// Ask the render thread to start the measurement over.
    pub fn request_reset(&self) {
        self.reset_requested.store(true, Ordering::Release);
    }

    fn take_reset(&self) -> bool {
        self.reset_requested.swap(false, Ordering::AcqRel)
    }
}

/// BS.1770-5 Annex 3: horizontal side speakers receive +1.5 dB;
/// front, rear (beyond 120 degrees), and height speakers receive unity.
/// Discrete channels have no declared position or LFE role.
fn channel_weights(layout: &acacia_audio_core::AudioSpeakerLayout) -> [f64; MAX_CHANNELS] {
    std::array::from_fn(|index| {
        if index >= layout.channels() {
            return 0.0;
        }
        match layout.speakers().map(|speakers| speakers[index]) {
            Some(acacia_audio_core::AudioSpeaker::LowFrequency) => 0.0,
            Some(acacia_audio_core::AudioSpeaker::SideLeft | acacia_audio_core::AudioSpeaker::SideRight) => 1.41,
            _ => 1.0,
        }
    })
}

fn dbtp(peak: f32) -> f32 {
    acacia_audio_core::units::linear_to_db_unclamped(peak)
}

/// The render-thread half of a loudness tap.
pub struct LoudnessAnalyzer {
    recording: crate::AnalysisRecording,
    shared: Arc<LoudnessShared>,
    sample_rate: u32,
    channels: usize,
    channel_weights: [f64; MAX_CHANNELS],
    weighting: KWeighting,
    states: [KState; MAX_CHANNELS],
    true_peak: TruePeak,
    histories: [PeakHistory; MAX_CHANNELS],
    integrator: Integrator,
    /// Frames in a 100 ms block, and how far into the current one we are.
    block_frames: usize,
    block_filled: usize,
    block_power: f64,
    peak: f32,
    dsp_sample: u64,
    _reservation: Option<acacia_audio_core::memory::MemoryReservation>,
}

impl LoudnessAnalyzer {
    /// A tap tuned to `sample_rate`; it retunes itself, starting over, when
    /// the audio arrives at another rate.
    pub fn new(
        sample_rate: u32,
        layout: &acacia_audio_core::AudioSpeakerLayout,
        memory: Option<&acacia_audio_core::AudioMemory>,
    ) -> Result<Self, acacia_audio_core::AudioError> {
        let reservation = crate::memory::AnalysisReservation::new(
            memory,
            size_of::<Self>() + layout.speakers().map_or(0, size_of_val),
            size_of::<LoudnessShared>(),
        )?;
        let mut analyzer = Self {
            recording: crate::AnalysisRecording::new(crate::RecordedAnalysisDefinition::Loudness {
                layout: layout.clone(),
                sample_rate,
            }),
            shared: Arc::new(LoudnessShared {
                _reservation: reservation.shared,
                ..Default::default()
            }),
            sample_rate: 0,
            channels: layout.channels(),
            channel_weights: channel_weights(layout),
            weighting: KWeighting::new(sample_rate),
            states: [KState::default(); MAX_CHANNELS],
            true_peak: TruePeak::new(sample_rate),
            histories: [PeakHistory::default(); MAX_CHANNELS],
            integrator: Integrator::new(),
            block_frames: 1,
            block_filled: 0,
            block_power: 0.0,
            peak: 0.0,
            dsp_sample: 0,
            _reservation: reservation.analyzer,
        };
        analyzer.retune(sample_rate);
        Ok(analyzer)
    }

    pub fn shared(&self) -> Arc<LoudnessShared> {
        Arc::clone(&self.shared)
    }

    /// Drain interpolation history without adding silence to the loudness
    /// windows. Incomplete 100 ms windows do not enter the gated distribution.
    pub(super) fn finish_offline(&mut self, end: u64) {
        for history in &mut self.histories {
            self.peak = self.peak.max(self.true_peak.finish(history));
        }
        let snapshot = self.shared.read().unwrap_or_default();
        self.shared.publish(
            &[
                snapshot.momentary_lufs,
                snapshot.short_term_lufs,
                snapshot.integrated_lufs,
                snapshot.max_momentary_lufs,
                snapshot.max_short_term_lufs,
                dbtp(self.peak),
                snapshot.loudness_range_lu,
                snapshot.percentile_10_lufs,
                snapshot.percentile_95_lufs,
            ],
            self.integrator.histogram(),
            self.sample_rate,
            end,
        );
    }

    fn retune(&mut self, sample_rate: u32) {
        self.sample_rate = sample_rate;
        self.weighting = KWeighting::new(sample_rate);
        self.true_peak = TruePeak::new(sample_rate);
        self.block_frames = (sample_rate / BLOCKS_PER_SECOND).max(1) as usize;
    }

    /// Forget everything heard and say so.
    fn start_over(&mut self) {
        self.states = [KState::default(); MAX_CHANNELS];
        self.histories = [PeakHistory::default(); MAX_CHANNELS];
        self.integrator.reset();
        self.block_filled = 0;
        self.block_power = 0.0;
        self.peak = 0.0;
        let mut levels = [f32::NEG_INFINITY; 9];
        levels[6] = 0.0;
        self.shared
            .publish(&levels, self.integrator.histogram(), self.sample_rate, self.dsp_sample);
    }

    fn finish_block(&mut self, dsp_sample: u64) {
        let power = self.block_power / self.block_frames as f64;
        self.block_power = 0.0;
        self.block_filled = 0;
        let Readings {
            momentary,
            short_term,
            integrated,
            max_momentary,
            max_short_term,
            percentile_10,
            percentile_95,
        } = self.integrator.push(power);
        self.dsp_sample = dsp_sample;
        self.shared.publish(
            &[
                momentary,
                short_term,
                integrated,
                max_momentary,
                max_short_term,
                dbtp(self.peak),
                if percentile_10.is_finite() {
                    (percentile_95 - percentile_10).max(0.0)
                } else {
                    0.0
                },
                percentile_10,
                percentile_95,
            ],
            self.integrator.histogram(),
            self.sample_rate,
            dsp_sample,
        );
    }
}

impl AudioAnalyzer for LoudnessAnalyzer {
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
        if channels != self.channels {
            return;
        }
        let reset = sample_rate == self.sample_rate && self.shared.take_reset();
        let reset = self
            .recording
            .observe(samples.len(), channels, sample_rate, start_sample, reset);
        if sample_rate != self.sample_rate {
            self.retune(sample_rate);
            self.start_over();
        } else if reset {
            self.start_over();
        }
        for (frame_index, frame) in samples.chunks_exact(channels).enumerate() {
            let mut power = 0.0;
            for (index, &sample) in frame.iter().enumerate().take(MAX_CHANNELS) {
                let peak = self.true_peak.push(&mut self.histories[index], sample);
                self.peak = self.peak.max(peak);
                let weight = self.channel_weights[index];
                if weight > 0.0 {
                    let weighted = self.weighting.process(&mut self.states[index], f64::from(sample));
                    power += weight * weighted * weighted;
                }
            }
            self.block_power += power;
            self.block_filled += 1;
            if self.block_filled == self.block_frames {
                self.finish_block(start_sample.saturating_add(frame_index as u64 + 1));
            }
        }
    }

    fn reset(&mut self) {
        self.recording.used();
        self.start_over();
    }

    fn name(&self) -> &'static str {
        "loudness"
    }
    fn recording(&self) -> Option<&dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&self.recording)
    }
    fn recording_mut(&mut self) -> Option<&mut dyn acacia_audio_capture_api::AnalyzerRecordingState> {
        Some(&mut self.recording)
    }
}

#[cfg(test)]
#[path = "tests/loudness.rs"]
mod tests;
