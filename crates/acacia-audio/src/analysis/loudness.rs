//! A loudness tap after ITU-R BS.1770-4. Every channel passes through the
//! K-weighting, the weighted powers of 100 ms blocks make the momentary
//! (400 ms), short-term (3 s) and gated integrated readings, and an
//! oversampling peak detector reads the true peak.

pub(super) mod filter;
mod integrate;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering, fence};

use crate::mixer::analysis::AudioAnalyzer;
use filter::{KState, KWeighting, PeakHistory, TruePeak};
use integrate::{Integrator, Readings};

/// Channels the tap weighs; any beyond are ignored.
const MAX_CHANNELS: usize = 8;
/// Reads that find the writer mid-publication before `read` gives up.
const MAX_READ_RETRIES: usize = 1024;
const BLOCKS_PER_SECOND: u32 = 10;

/// The loudness of a bus, as the game reads it. Levels are in LUFS, dB
/// relative to full scale after K-weighting; minus infinity means nothing
/// loud enough to measure has been heard.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct LoudnessSnapshot {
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
    /// The rate the measured audio ran at.
    pub sample_rate: u32,
    /// The output DSP clock just past the last sample measured.
    pub dsp_sample: u64,
    /// Publications since the tap started, one per 100 ms block and one
    /// per reset; the same value as last time means nothing new.
    pub sequence: u64,
}

impl Default for LoudnessSnapshot {
    fn default() -> Self {
        Self {
            momentary_lufs: f32::NEG_INFINITY,
            short_term_lufs: f32::NEG_INFINITY,
            integrated_lufs: f32::NEG_INFINITY,
            max_momentary_lufs: f32::NEG_INFINITY,
            max_short_term_lufs: f32::NEG_INFINITY,
            true_peak_dbtp: f32::NEG_INFINITY,
            sample_rate: 0,
            dsp_sample: 0,
            sequence: 0,
        }
    }
}

/// The latest reading, written by the render thread and read by the game
/// under the same sequence lock the spectrum tap uses, plus the game's
/// request to start over.
#[derive(Debug, Default)]
pub(crate) struct LoudnessShared {
    sequence: AtomicU64,
    dsp_sample: AtomicU64,
    sample_rate: AtomicU32,
    levels: [AtomicU32; 6],
    reset_requested: AtomicBool,
}

impl LoudnessShared {
    /// Store one reading: the six levels in snapshot order. Only the
    /// render thread calls this.
    pub(super) fn publish(&self, levels: &[f32; 6], sample_rate: u32, dsp_sample: u64) {
        let sequence = self.sequence.load(Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(1), Ordering::Relaxed);
        fence(Ordering::Release);
        for (slot, level) in self.levels.iter().zip(levels) {
            slot.store(level.to_bits(), Ordering::Relaxed);
        }
        self.sample_rate.store(sample_rate, Ordering::Relaxed);
        self.dsp_sample.store(dsp_sample, Ordering::Relaxed);
        self.sequence
            .store(sequence.wrapping_add(2), Ordering::Release);
    }

    /// The latest reading; `None` while nothing has been published or
    /// when the writer kept overtaking the read.
    pub(crate) fn read(&self) -> Option<LoudnessSnapshot> {
        if self.sequence.load(Ordering::Acquire) == 0 {
            return None;
        }
        for _ in 0..MAX_READ_RETRIES {
            let before = self.sequence.load(Ordering::Acquire);
            if before & 1 == 1 {
                std::hint::spin_loop();
                continue;
            }
            let levels = self
                .levels
                .each_ref()
                .map(|level| f32::from_bits(level.load(Ordering::Relaxed)));
            let sample_rate = self.sample_rate.load(Ordering::Relaxed);
            let dsp_sample = self.dsp_sample.load(Ordering::Relaxed);
            fence(Ordering::Acquire);
            if self.sequence.load(Ordering::Relaxed) == before {
                return Some(LoudnessSnapshot {
                    momentary_lufs: levels[0],
                    short_term_lufs: levels[1],
                    integrated_lufs: levels[2],
                    max_momentary_lufs: levels[3],
                    max_short_term_lufs: levels[4],
                    true_peak_dbtp: levels[5],
                    sample_rate,
                    dsp_sample,
                    sequence: before / 2,
                });
            }
        }
        None
    }

    /// Ask the render thread to start the measurement over.
    pub(crate) fn request_reset(&self) {
        self.reset_requested.store(true, Ordering::Release);
    }

    fn take_reset(&self) -> bool {
        self.reset_requested.swap(false, Ordering::AcqRel)
    }
}

/// The weight BS.1770 gives a channel, taking buses of six or eight
/// channels in WAVE order: the fourth carries the LFE and counts for
/// nothing, those behind the listener count 1.41, every other channel one.
fn channel_weight(index: usize, channels: usize) -> f64 {
    match (channels, index) {
        (6 | 8, 3) => 0.0,
        (6 | 8, 4..) => 1.41,
        _ => 1.0,
    }
}

fn dbtp(peak: f32) -> f32 {
    if peak > 0.0 {
        20.0 * peak.log10()
    } else {
        f32::NEG_INFINITY
    }
}

/// The render-thread half of a loudness tap.
pub(crate) struct LoudnessAnalyzer {
    shared: Arc<LoudnessShared>,
    sample_rate: u32,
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
}

impl LoudnessAnalyzer {
    /// A tap tuned to `sample_rate`; it retunes itself, starting over, when
    /// the audio arrives at another rate.
    pub(crate) fn new(sample_rate: u32) -> Self {
        let mut analyzer = Self {
            shared: Arc::new(LoudnessShared::default()),
            sample_rate: 0,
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
        };
        analyzer.retune(sample_rate);
        analyzer
    }

    pub(crate) fn shared(&self) -> Arc<LoudnessShared> {
        Arc::clone(&self.shared)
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
        self.shared
            .publish(&[f32::NEG_INFINITY; 6], self.sample_rate, self.dsp_sample);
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
            ],
            self.sample_rate,
            dsp_sample,
        );
    }
}

impl AudioAnalyzer for LoudnessAnalyzer {
    fn analyze(&mut self, samples: &[f32], channels: usize, sample_rate: u32, start_sample: u64) {
        if sample_rate != self.sample_rate {
            self.retune(sample_rate);
            self.start_over();
        } else if self.shared.take_reset() {
            self.start_over();
        }
        let channels = channels.max(1);
        for (frame_index, frame) in samples.chunks_exact(channels).enumerate() {
            let mut power = 0.0;
            for (index, &sample) in frame.iter().enumerate().take(MAX_CHANNELS) {
                let peak = self.true_peak.push(&mut self.histories[index], sample);
                self.peak = self.peak.max(peak);
                let weight = channel_weight(index, channels);
                if weight > 0.0 {
                    let weighted = self
                        .weighting
                        .process(&mut self.states[index], f64::from(sample));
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
        self.start_over();
    }

    fn name(&self) -> &'static str {
        "loudness"
    }
}
