use super::BeatClock;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Quantization {
    Immediate,
    NextBeat,
    NextHalfBeat,
    NextBar,
    NextBeatMultiple(u8),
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
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatTracker {
    last_beat: i64,
    last_bar: i64,
}

impl BeatTracker {
    pub fn new() -> Self {
        Self {
            last_beat: 0,
            last_bar: 0,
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

        self.last_beat = current_beat;
        notices.into_iter()
    }
}

impl Default for BeatTracker {
    fn default() -> Self {
        Self::new()
    }
}

impl BeatClock {
    pub fn quantize(&self, quantization: Quantization) -> u64 {
        let current_sample = self.clock_sample();
        let beat_step = match quantization {
            Quantization::Immediate => return current_sample,
            Quantization::NextBeat => 1.0,
            Quantization::NextHalfBeat => 0.5,
            Quantization::NextBar => f64::from(self.signature().0),
            Quantization::NextBeatMultiple(multiple) => f64::from(multiple.max(1)),
        };
        let current_beat = self.beat_for_sample(current_sample);
        let mut grid_beat = (current_beat / beat_step).floor() * beat_step;
        let mut grid_sample = self.sample_for_beat(grid_beat);
        while grid_sample < current_sample {
            grid_beat += beat_step;
            grid_sample = self.sample_for_beat(grid_beat);
        }
        grid_sample
    }
}

#[cfg(test)]
#[path = "../tests/clock/scheduling/mod.rs"]
mod tests;
