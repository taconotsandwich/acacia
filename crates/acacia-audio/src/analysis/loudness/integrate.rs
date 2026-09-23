//! Turning the K-weighted power of 100 ms blocks into the readings
//! BS.1770 defines: the last 400 ms, the last 3 s, and the gated whole.

/// Blocks in the 3 s window.
const SHORT_TERM_BLOCKS: usize = 30;
/// Blocks in the 400 ms window.
const MOMENTARY_BLOCKS: usize = 4;
/// Bins of 0.1 LU from the absolute gate up to +30 LUFS. A bin keeps the
/// count and the exact power sum of the blocks that fell in it, so the
/// gated mean is exact and only the gate itself is quantized.
const BINS: usize = 1000;
/// Blocks quieter than this never count.
const ABSOLUTE_GATE_LUFS: f64 = -70.0;
/// The relative gate sits this far under the mean of what passed the
/// absolute one.
const RELATIVE_GATE_LU: f64 = 10.0;

/// The loudness of a mean K-weighted power; silence is minus infinity.
pub(super) fn lufs(power: f64) -> f32 {
    if power > 0.0 {
        (-0.691 + 10.0 * power.log10()) as f32
    } else {
        f32::NEG_INFINITY
    }
}

/// The bin a power lands in, or `None` under the absolute gate.
fn bin_of(power: f64) -> Option<usize> {
    let level = -0.691 + 10.0 * power.log10();
    if level <= ABSOLUTE_GATE_LUFS {
        return None;
    }
    Some((((level - ABSOLUTE_GATE_LUFS) * 10.0) as usize).min(BINS - 1))
}

/// The readings after one more block, in LUFS.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Readings {
    pub(super) momentary: f32,
    pub(super) short_term: f32,
    pub(super) integrated: f32,
    pub(super) max_momentary: f32,
    pub(super) max_short_term: f32,
}

pub(super) struct Integrator {
    /// The newest 3 s of block powers, the newest just before `head`.
    blocks: [f64; SHORT_TERM_BLOCKS],
    head: usize,
    /// Blocks held, up to the window.
    held: usize,
    counts: [u32; BINS],
    powers: [f64; BINS],
    max_momentary: f64,
    max_short_term: f64,
}

impl Integrator {
    pub(super) fn new() -> Self {
        Self {
            blocks: [0.0; SHORT_TERM_BLOCKS],
            head: 0,
            held: 0,
            counts: [0; BINS],
            powers: [0.0; BINS],
            max_momentary: 0.0,
            max_short_term: 0.0,
        }
    }

    pub(super) fn reset(&mut self) {
        *self = Self::new();
    }

    /// Take the mean K-weighted power of one more 100 ms block.
    pub(super) fn push(&mut self, power: f64) -> Readings {
        self.blocks[self.head] = power;
        self.head = (self.head + 1) % SHORT_TERM_BLOCKS;
        self.held = (self.held + 1).min(SHORT_TERM_BLOCKS);
        let momentary = self.window(MOMENTARY_BLOCKS);
        let short_term = self.window(SHORT_TERM_BLOCKS);
        if let Some(power) = momentary {
            self.max_momentary = self.max_momentary.max(power);
            if let Some(bin) = bin_of(power) {
                self.counts[bin] += 1;
                self.powers[bin] += power;
            }
        }
        if let Some(power) = short_term {
            self.max_short_term = self.max_short_term.max(power);
        }
        Readings {
            momentary: momentary.map_or(f32::NEG_INFINITY, lufs),
            short_term: short_term.map_or(f32::NEG_INFINITY, lufs),
            integrated: self.integrated(),
            max_momentary: lufs(self.max_momentary),
            max_short_term: lufs(self.max_short_term),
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

    /// The gated mean: the 400 ms blocks over the absolute gate set a
    /// relative gate 10 LU under their mean, and those over both are
    /// averaged.
    fn integrated(&self) -> f32 {
        let (count, power) = self.sum_from(0);
        if count == 0 {
            return f32::NEG_INFINITY;
        }
        let threshold = power / count as f64 * 10.0_f64.powf(-RELATIVE_GATE_LU / 10.0);
        let (count, power) = self.sum_from(bin_of(threshold).unwrap_or(0));
        if count == 0 {
            f32::NEG_INFINITY
        } else {
            lufs(power / count as f64)
        }
    }

    fn sum_from(&self, first: usize) -> (u64, f64) {
        let count = self.counts[first..].iter().map(|&n| u64::from(n)).sum();
        let power = self.powers[first..].iter().sum();
        (count, power)
    }
}
