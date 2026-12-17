use crate::clock::beat_clock::{BeatClock, BeatClockInternal};

pub mod tracker;
pub use tracker::BeatTracker;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
#[serde(tag = "type", content = "multiple", rename_all = "snake_case")]
pub enum Quantization {
    Immediate,
    NextBeat,
    NextHalfBeat,
    NextBar,
    NextBeatMultiple(u8),
    NextWholeNote,
    NextHalfNote,
    NextQuarterNote,
    NextEighthNote,
    NextSixteenthNote,
    NextThirtySecondNote,
    NextDottedWholeNote,
    NextDottedHalfNote,
    NextDottedQuarterNote,
    NextDottedEighthNote,
    NextDottedSixteenthNote,
    NextDottedThirtySecondNote,
    NextWholeNoteTriplet,
    NextHalfNoteTriplet,
    NextQuarterNoteTriplet,
    NextEighthNoteTriplet,
    NextSixteenthNoteTriplet,
    NextThirtySecondNoteTriplet,
    /// The grid selected by `BeatClock::ticks_per_quarter_note` (default 480).
    NextTick,
    /// One whole note divided into this nonzero number of equal parts.
    NextNoteDivision(u8),
}

impl Quantization {
    /// Stable `(kind, multiple)` ABI wire pair shared across event transport and FFI.
    #[doc(hidden)]
    pub const fn wire_code(self) -> (u8, u8) {
        match self {
            Self::Immediate => (0, 1),
            Self::NextBeat => (1, 1),
            Self::NextHalfBeat => (2, 1),
            Self::NextBar => (3, 1),
            Self::NextBeatMultiple(value) => (4, value),
            Self::NextWholeNote => (5, 1),
            Self::NextHalfNote => (6, 1),
            Self::NextQuarterNote => (7, 1),
            Self::NextEighthNote => (8, 1),
            Self::NextSixteenthNote => (9, 1),
            Self::NextThirtySecondNote => (10, 1),
            Self::NextDottedWholeNote => (11, 1),
            Self::NextDottedHalfNote => (12, 1),
            Self::NextDottedQuarterNote => (13, 1),
            Self::NextDottedEighthNote => (14, 1),
            Self::NextDottedSixteenthNote => (15, 1),
            Self::NextDottedThirtySecondNote => (16, 1),
            Self::NextWholeNoteTriplet => (17, 1),
            Self::NextHalfNoteTriplet => (18, 1),
            Self::NextQuarterNoteTriplet => (19, 1),
            Self::NextEighthNoteTriplet => (20, 1),
            Self::NextSixteenthNoteTriplet => (21, 1),
            Self::NextThirtySecondNoteTriplet => (22, 1),
            Self::NextTick => (23, 1),
            Self::NextNoteDivision(value) => (24, value),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum BeatNotice {
    Beat {
        beat: f64,
        bar: u32,
        beat_in_bar: u8,
        dsp_sample: u64,
    },
    Bar {
        bar: u32,
        dsp_sample: u64,
    },
    /// A grid line of a subscribed subdivision (`BeatClock::subscribe_subdivision`).
    /// `index` counts grid lines within the bar, starting at 0 for its first
    /// line. The grid stays anchored at the clock origin across bar boundaries.
    Subdivision {
        quantization: Quantization,
        index: u32,
        bar: u32,
        beat: f64,
        dsp_sample: u64,
    },
}

impl BeatNotice {
    pub fn dsp_sample(&self) -> u64 {
        match self {
            Self::Beat { dsp_sample, .. } | Self::Bar { dsp_sample, .. } | Self::Subdivision { dsp_sample, .. } => {
                *dsp_sample
            }
        }
    }
}

impl BeatClock {
    /// The first grid sample at or after the clock, anchored at its origin.
    /// Note values use the time-signature denominator; beat and bar grids use
    /// its pulse and numerator. Dotted values last 3/2 of a note, triplets 2/3.
    /// Tempo-map changes preserve the grid in musical time.
    pub fn quantize(&self, quantization: Quantization) -> u64 {
        let current_sample = self.clock_sample();
        self.quantized_position(quantization, current_sample)
            .map_or(current_sample, |(_, sample)| sample)
    }

    pub(super) fn quantized_position(&self, quantization: Quantization, current_sample: u64) -> Option<(f64, u64)> {
        let (numerator, denominator) = self.grid_ratio(quantization)?;
        let numerator = f64::from(numerator);
        let denominator = f64::from(denominator);
        let current_beat = self.beat_for_sample(current_sample);
        let mut line = (current_beat * denominator / numerator).floor();
        let mut grid_sample = self.sample_for_beat(line * numerator / denominator);
        while grid_sample < current_sample {
            // Derive each point from its integer grid index, avoiding repeated
            // fractional additions. next_up also makes progress beyond 2^53.
            line = (line + 1.0).max(line.next_up());
            grid_sample = self.sample_for_beat(line * numerator / denominator);
        }
        Some((line * numerator / denominator, grid_sample))
    }

    pub(super) fn grid_ratio(&self, quantization: Quantization) -> Option<(u32, u32)> {
        quantization.grid_ratio(self.signature(), self.ticks_per_quarter_note())
    }
}

impl Quantization {}

#[cfg(test)]
#[path = "../tests/clock/scheduling/mod.rs"]
mod tests;

pub const MAX_PENDING_NOTICES: usize = 4096;

pub trait QuantizationInternal: Sized {
    /// Beats between grid lines as a ratio, under a time signature and tick
    /// resolution. None for `Immediate`, which has no grid.
    fn grid_ratio(self, signature: (u8, u8), ticks_per_quarter_note: u16) -> Option<(u32, u32)>;
}

impl QuantizationInternal for Quantization {
    /// Beats between grid lines as a ratio, under a time signature and tick
    /// resolution. None for `Immediate`, which has no grid.
    fn grid_ratio(self, signature: (u8, u8), ticks_per_quarter_note: u16) -> Option<(u32, u32)> {
        let beat_unit = u32::from(signature.1);
        let (numerator, denominator) = match self {
            Quantization::Immediate => return None,
            Quantization::NextBeat => (1, 1),
            Quantization::NextHalfBeat => (1, 2),
            Quantization::NextBar => (u32::from(signature.0), 1),
            Quantization::NextBeatMultiple(multiple) => (u32::from(multiple.max(1)), 1),
            Quantization::NextWholeNote => (beat_unit, 1),
            Quantization::NextHalfNote => (beat_unit, 2),
            Quantization::NextQuarterNote => (beat_unit, 4),
            Quantization::NextEighthNote => (beat_unit, 8),
            Quantization::NextSixteenthNote => (beat_unit, 16),
            Quantization::NextThirtySecondNote => (beat_unit, 32),
            Quantization::NextNoteDivision(division) => (beat_unit, u32::from(division.max(1))),
            Quantization::NextTick => (beat_unit, 4 * u32::from(ticks_per_quarter_note)),
            Quantization::NextDottedWholeNote => (beat_unit * 3, 2),
            Quantization::NextDottedHalfNote => (beat_unit * 3, 4),
            Quantization::NextDottedQuarterNote => (beat_unit * 3, 8),
            Quantization::NextDottedEighthNote => (beat_unit * 3, 16),
            Quantization::NextDottedSixteenthNote => (beat_unit * 3, 32),
            Quantization::NextDottedThirtySecondNote => (beat_unit * 3, 64),
            Quantization::NextWholeNoteTriplet => (beat_unit * 2, 3),
            Quantization::NextHalfNoteTriplet => (beat_unit * 2, 6),
            Quantization::NextQuarterNoteTriplet => (beat_unit * 2, 12),
            Quantization::NextEighthNoteTriplet => (beat_unit * 2, 24),
            Quantization::NextSixteenthNoteTriplet => (beat_unit * 2, 48),
            Quantization::NextThirtySecondNoteTriplet => (beat_unit * 2, 96),
        };
        Some((numerator, denominator))
    }
}
