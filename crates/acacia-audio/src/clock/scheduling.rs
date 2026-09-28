use super::BeatClock;

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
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
    /// `index` counts the lines of the bar from its bar line, which is line 0.
    Subdivision {
        division: u8,
        index: u32,
        bar: u32,
        beat: f64,
        dsp_sample: u64,
    },
}

impl BeatNotice {
    pub fn dsp_sample(&self) -> u64 {
        match self {
            Self::Beat { dsp_sample, .. }
            | Self::Bar { dsp_sample, .. }
            | Self::Subdivision { dsp_sample, .. } => *dsp_sample,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatTracker {
    last_beat: i64,
    last_bar: i64,
    last_sample: u64,
}

impl BeatTracker {
    pub fn new() -> Self {
        Self {
            last_beat: 0,
            last_bar: 0,
            last_sample: 0,
        }
    }

    pub fn poll(&mut self, clock: &BeatClock) -> impl Iterator<Item = BeatNotice> + use<> {
        let sample = clock.clock_sample();
        let current_beat = clock.whole_beat_for_sample(sample).min(i64::MAX as u64) as i64;
        let beats_per_bar = i64::from(clock.signature().0);
        let mut notices = Vec::new();

        for beat in self.last_beat.saturating_add(1)..=current_beat {
            let bar_index = beat / beats_per_bar;
            let bar = u32::try_from(bar_index.saturating_add(1)).unwrap_or(u32::MAX);
            let beat_in_bar = (beat % beats_per_bar) as u8;
            let dsp_sample = clock.sample_for_beat(beat as f64);
            notices.push(BeatNotice::Beat {
                beat: beat as f64,
                bar,
                beat_in_bar,
                dsp_sample,
            });
            if beat % beats_per_bar == 0 {
                self.last_bar = bar_index;
                let bar = u32::try_from(self.last_bar.saturating_add(1)).unwrap_or(u32::MAX);
                notices.push(BeatNotice::Bar { bar, dsp_sample });
            }
        }

        self.subdivision_notices(clock, sample, &mut notices);
        notices.sort_by_key(BeatNotice::dsp_sample);
        self.last_beat = current_beat;
        self.last_sample = sample;
        notices.into_iter()
    }

    /// The grid lines of every subscribed subdivision crossed since the last
    /// poll. The grid restarts at each bar line, so a division that does not
    /// divide the bar evenly leaves the bar's remainder without a line. Line
    /// positions come from integer products, so a line that meets a beat lands
    /// on the beat's sample.
    fn subdivision_notices(&self, clock: &BeatClock, sample: u64, notices: &mut Vec<BeatNotice>) {
        let (beats_per_bar, beat_unit) = clock.signature();
        let first_bar = clock.whole_beat_for_sample(self.last_sample) / u64::from(beats_per_bar);
        for &division in clock.subdivisions() {
            let lines_per_bar = u64::from(beats_per_bar) * u64::from(division);
            let mut bar_index = first_bar;
            let mut index = 0u32;
            loop {
                if u64::from(index) * u64::from(beat_unit) >= lines_per_bar {
                    bar_index += 1;
                    index = 0;
                    continue;
                }
                let beat = (bar_index * u64::from(beats_per_bar)) as f64
                    + f64::from(index * u32::from(beat_unit)) / f64::from(division);
                let dsp_sample = clock.sample_for_beat(beat);
                if dsp_sample > sample {
                    break;
                }
                // The origin is not a line, as it is not a beat.
                if dsp_sample > self.last_sample && beat > 0.0 {
                    notices.push(BeatNotice::Subdivision {
                        division,
                        index,
                        bar: u32::try_from(bar_index + 1).unwrap_or(u32::MAX),
                        beat,
                        dsp_sample,
                    });
                }
                index += 1;
            }
        }
    }
}

impl Default for BeatTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl BeatClock {
    /// The first grid sample at or after the clock, anchored at its origin.
    /// Note values use the time-signature denominator; beat and bar grids use
    /// its pulse and numerator. Dotted values last 3/2 of a note, triplets 2/3.
    /// Tempo-map changes preserve the grid in musical time.
    pub fn quantize(&self, quantization: Quantization) -> u64 {
        let current_sample = self.clock_sample();
        let beat_unit = u32::from(self.signature().1);
        let (numerator, denominator) = match quantization {
            Quantization::Immediate => return current_sample,
            Quantization::NextBeat => (1, 1),
            Quantization::NextHalfBeat => (1, 2),
            Quantization::NextBar => (u32::from(self.signature().0), 1),
            Quantization::NextBeatMultiple(multiple) => (u32::from(multiple.max(1)), 1),
            Quantization::NextWholeNote => (beat_unit, 1),
            Quantization::NextHalfNote => (beat_unit, 2),
            Quantization::NextQuarterNote => (beat_unit, 4),
            Quantization::NextEighthNote => (beat_unit, 8),
            Quantization::NextSixteenthNote => (beat_unit, 16),
            Quantization::NextThirtySecondNote => (beat_unit, 32),
            Quantization::NextTick => (beat_unit, 4 * u32::from(self.ticks_per_quarter_note())),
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
        grid_sample
    }
}

#[cfg(test)]
#[path = "../tests/clock/scheduling/mod.rs"]
mod tests;
