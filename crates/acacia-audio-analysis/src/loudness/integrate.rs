//! Turning the K-weighted power of 100 ms blocks into the readings
//! BS.1770 defines: the last 400 ms, the last 3 s, and the gated whole.

pub(super) use super::histogram::lufs;
use super::histogram::{BINS, Histogram};

/// Blocks in the 3 s window.
const SHORT_TERM_BLOCKS: usize = 30;
/// Blocks in the 400 ms window.
const MOMENTARY_BLOCKS: usize = 4;
/// The relative gate sits this far under the mean of what passed the
/// absolute one.
const RELATIVE_GATE_LU: f64 = 10.0;
test_access! {

/// The readings after one more block, in LUFS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Readings {
    pub(super) momentary: f32,
    pub(super) short_term: f32,
    pub(super) integrated: f32,
    pub(super) max_momentary: f32,
    pub(super) max_short_term: f32,
    pub(super) percentile_10: f32,
    pub(super) percentile_95: f32,
}
}

test_access! {

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Integrator {
    /// The newest 3 s of block powers, the newest just before `head`.
    blocks: [f64; SHORT_TERM_BLOCKS],
    head: usize,
    /// Blocks held, up to the window.
    held: usize,
    momentary_histogram: Histogram,
    short_term_histogram: Histogram,
    max_momentary: f64,
    max_short_term: f64,
}
}

impl Integrator {
    pub(super) fn valid(&self) -> bool {
        self.head < SHORT_TERM_BLOCKS
            && self.held <= SHORT_TERM_BLOCKS
            && self
                .blocks
                .iter()
                .chain([&self.max_momentary, &self.max_short_term])
                .all(|power| power.is_finite() && *power >= 0.0)
            && self.momentary_histogram.valid()
            && self.short_term_histogram.valid()
    }

    pub(super) fn new() -> Self {
        Self {
            blocks: [0.0; SHORT_TERM_BLOCKS],
            head: 0,
            held: 0,
            momentary_histogram: Histogram::new(),
            short_term_histogram: Histogram::new(),
            max_momentary: 0.0,
            max_short_term: 0.0,
        }
    }
    test_access! {

        pub(super) fn reset(&mut self) {
            *self = Self::new();
        }
    }

    test_access! {

        /// Take the mean K-weighted power of one more 100 ms block.
        pub(super) fn push(&mut self, power: f64) -> Readings {
            self.blocks[self.head] = power;
            self.head = (self.head + 1) % SHORT_TERM_BLOCKS;
            self.held = (self.held + 1).min(SHORT_TERM_BLOCKS);
            let momentary = self.window(MOMENTARY_BLOCKS);
            let short_term = self.window(SHORT_TERM_BLOCKS);
            if let Some(power) = momentary {
                self.max_momentary = self.max_momentary.max(power);
                self.momentary_histogram.push(power);
            }
            if let Some(power) = short_term {
                self.max_short_term = self.max_short_term.max(power);
                self.short_term_histogram.push(power);
            }
            let (percentile_10, percentile_95) = self.short_term_histogram.percentiles();
            Readings {
                momentary: momentary.map_or(f32::NEG_INFINITY, lufs),
                short_term: short_term.map_or(f32::NEG_INFINITY, lufs),
                integrated: self.momentary_histogram.integrated(RELATIVE_GATE_LU),
                max_momentary: lufs(self.max_momentary),
                max_short_term: lufs(self.max_short_term),
                percentile_10,
                percentile_95,
            }
        }
    }

    /// The mean power of the newest `blocks`, once that many have arrived.
    fn window(&self, blocks: usize) -> Option<f64> {
        if self.held < blocks {
            return None;
        }
        let sum: f64 = (1..=blocks)
            .map(|back| self.blocks[(self.head + SHORT_TERM_BLOCKS - back) % SHORT_TERM_BLOCKS])
            .sum();
        Some(sum / blocks as f64)
    }

    pub(super) fn histogram(&self) -> &[u64; BINS] {
        &self.short_term_histogram.counts
    }
}
