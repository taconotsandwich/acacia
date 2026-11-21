//! Bounded 0.1 LU histograms retain exact power sums for relative gating.

test_access! {

pub(super) const BINS: usize = 1000;
}

pub(super) const MIN_LUFS: f32 = -70.0;
pub(super) const BIN_WIDTH_LU: f32 = 0.1;
test_access! {

pub(super) fn lufs(power: f64) -> f32 {
    if power > 0.0 {
        (-0.691 + 10.0 * power.log10()) as f32
    } else {
        f32::NEG_INFINITY
    }
}
}

fn bin_of(power: f64) -> Option<usize> {
    let level = -0.691 + 10.0 * power.log10();
    if !level.is_finite() || level <= f64::from(MIN_LUFS) {
        return None;
    }
    Some((((level - f64::from(MIN_LUFS)) * 10.0) as usize).min(BINS - 1))
}
test_access! {

#[derive(serde::Serialize, serde::Deserialize)]
pub(super) struct Histogram {
    #[serde(with = "crate::analysis::snapshot::array")]
    pub(super) counts: [u64; BINS],
    #[serde(with = "crate::analysis::snapshot::array")]
    powers: [f64; BINS],
}
}

impl Histogram {
    pub(super) fn valid(&self) -> bool {
        self.counts.iter().zip(&self.powers).all(|(count, power)| {
            power.is_finite() && *power >= 0.0 && (*count == 0) == (*power == 0.0)
        })
    }

    pub(super) fn new() -> Self {
        Self {
            counts: [0; BINS],
            powers: [0.0; BINS],
        }
    }
    test_access! {

        pub(super) fn push(&mut self, power: f64) {
            if let Some(bin) = bin_of(power)
                && self.counts[bin] != u64::MAX
            {
                self.counts[bin] += 1;
                self.powers[bin] += power;
            }
        }
    }

    fn sum_from(&self, first: usize) -> (u64, f64) {
        let count = self.counts[first..]
            .iter()
            .fold(0_u64, |sum, count| sum.saturating_add(*count));
        (count, self.powers[first..].iter().sum())
    }

    fn first(&self, relative_gate_lu: f64) -> Option<usize> {
        let (count, power) = self.sum_from(0);
        if count == 0 {
            return None;
        }
        let threshold = power / count as f64 * 10.0_f64.powf(-relative_gate_lu / 10.0);
        Some(bin_of(threshold).unwrap_or(0))
    }

    pub(super) fn integrated(&self, relative_gate_lu: f64) -> f32 {
        let Some(first) = self.first(relative_gate_lu) else {
            return f32::NEG_INFINITY;
        };
        let (count, power) = self.sum_from(first);
        if count == 0 {
            f32::NEG_INFINITY
        } else {
            lufs(power / count as f64)
        }
    }

    /// EBU Tech 3342: short-term windows, -70 LUFS absolute gate, -20 LU
    /// relative gate, then the 10th and 95th percentiles. Bin centers bound
    /// quantization error to 0.05 LU within the histogram's finite range.
    pub(super) fn percentiles(&self) -> (f32, f32) {
        let Some(first) = self.first(20.0) else {
            return (f32::NEG_INFINITY, f32::NEG_INFINITY);
        };
        let (count, _) = self.sum_from(first);
        if count == 0 {
            return (f32::NEG_INFINITY, f32::NEG_INFINITY);
        }
        let rank = |percent: f64| ((count - 1) as f64 * percent).round() as u64;
        (
            self.percentile(first, rank(0.10)),
            self.percentile(first, rank(0.95)),
        )
    }

    fn percentile(&self, first: usize, mut rank: u64) -> f32 {
        for (bin, &count) in self.counts.iter().enumerate().skip(first) {
            if rank < count {
                return MIN_LUFS + (bin as f32 + 0.5) * BIN_WIDTH_LU;
            }
            rank = rank.saturating_sub(count);
        }
        f32::NEG_INFINITY
    }
}
