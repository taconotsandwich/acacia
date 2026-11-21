use super::{BeatNotice, Quantization};
use crate::clock::beat_clock::BeatClock;
use crate::clock::beat_clock::BeatClockInternal;
use crate::ports::ControlHost;

const MAX_NOTICES: usize = super::MAX_PENDING_NOTICES;

/// Bounded catch-up on the musical clock. A poll retains the latest 4096
/// notices in timestamp order and counts older omitted notices. Grid edits
/// apply to the interval since the last poll; already reported samples never
/// replay. Several grid lines may share a floored DSP sample.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BeatTracker<H: ControlHost> {
    host: std::marker::PhantomData<fn() -> H>,
    last_sample: u64,
    dropped: u64,
}
test_access! {

#[derive(Clone, Copy)]
enum Kind {
    Beat,
    Bar,
    Subdivision(Quantization),
}
}

struct Cursor {
    kind: Kind,
    ratio: (u32, u32),
    first: u64,
    last: Option<u64>,
    sample: u64,
}

impl<H: ControlHost> BeatTracker<H> {
    pub fn new() -> Self {
        Self {
            host: std::marker::PhantomData,
            last_sample: 0,
            dropped: 0,
        }
    }

    /// Original musical notices omitted by bounded catch-up, not copies in
    /// the Rust and managed event queues.
    pub fn dropped_notices(&self) -> u64 {
        self.dropped
    }

    pub fn poll(&mut self, clock: &BeatClock<H>) -> impl Iterator<Item = BeatNotice> + use<H> {
        let sample = clock.clock_sample();
        if sample <= self.last_sample {
            self.last_sample = sample;
            return Vec::new().into_iter();
        }
        let mut cursors = Vec::with_capacity(clock.subdivisions().len() + 2);
        let kinds = [Kind::Beat, Kind::Bar]
            .into_iter()
            .chain(clock.subdivisions().iter().copied().map(Kind::Subdivision));
        let mut available = 0u128;
        for kind in kinds {
            let quantization = match kind {
                Kind::Beat => Quantization::NextBeat,
                Kind::Bar => Quantization::NextBar,
                Kind::Subdivision(value) => value,
            };
            let ratio = clock
                .grid_ratio(quantization)
                .expect("subscribed musical grid");
            let Some(first) = last_line(clock, ratio, self.last_sample).checked_add(1) else {
                continue;
            };
            let last = last_line(clock, ratio, sample);
            if first <= last {
                available += u128::from(last - first) + 1;
                cursors.push(Cursor {
                    kind,
                    ratio,
                    first,
                    last: Some(last),
                    sample: sample_for_line(clock, ratio, last),
                });
            }
        }
        let mut notices = Vec::with_capacity(available.min(MAX_NOTICES as u128) as usize);
        // Each cursor caches its sample. Scanning this bounded set avoids
        // materializing the full history after a suspended game update.
        while notices.len() < MAX_NOTICES {
            let Some(index) = cursors
                .iter()
                .enumerate()
                .filter(|(_, cursor)| cursor.last.is_some())
                .max_by_key(|(index, cursor)| (cursor.sample, *index))
                .map(|(index, _)| index)
            else {
                break;
            };
            let cursor = &mut cursors[index];
            let line = cursor.last.expect("selected cursor");
            notices.push(cursor.notice(clock, line));
            cursor.last = (line > cursor.first).then(|| line - 1);
            if let Some(previous) = cursor.last {
                cursor.sample = sample_for_line(clock, cursor.ratio, previous);
            }
        }
        let omitted = available - notices.len() as u128;
        self.dropped = self
            .dropped
            .saturating_add(u64::try_from(omitted).unwrap_or(u64::MAX));
        self.last_sample = sample;
        notices.reverse();
        notices.into_iter()
    }
}

impl<H: ControlHost> Default for BeatTracker<H> {
    fn default() -> Self {
        Self::new()
    }
}

impl Cursor {
    fn notice<H: ControlHost>(&self, clock: &BeatClock<H>, line: u64) -> BeatNotice {
        let (numerator, denominator) = self.ratio;
        let beats_per_bar = u64::from(clock.signature().0);
        let scaled = u128::from(line) * u128::from(numerator);
        let bar_width = u128::from(beats_per_bar) * u128::from(denominator);
        let bar_index = scaled / bar_width;
        let bar = u32::try_from(bar_index + 1).unwrap_or(u32::MAX);
        let beat = line as f64 * f64::from(numerator) / f64::from(denominator);
        match self.kind {
            Kind::Beat => BeatNotice::Beat {
                beat,
                bar,
                beat_in_bar: (line % beats_per_bar) as u8,
                dsp_sample: self.sample,
            },
            Kind::Bar => BeatNotice::Bar {
                bar,
                dsp_sample: self.sample,
            },
            Kind::Subdivision(quantization) => {
                let first_in_bar = (bar_index * bar_width).div_ceil(u128::from(numerator));
                let index = u32::try_from(u128::from(line) - first_in_bar).unwrap_or(u32::MAX);
                BeatNotice::Subdivision {
                    quantization,
                    index,
                    bar,
                    beat,
                    dsp_sample: self.sample,
                }
            }
        }
    }
}

fn sample_for_line<H: ControlHost>(
    clock: &BeatClock<H>,
    (numerator, denominator): (u32, u32),
    line: u64,
) -> u64 {
    clock.sample_for_beat(line as f64 * f64::from(numerator) / f64::from(denominator))
}

// The integer search remains bounded with very dense grids, a saturated DSP
// clock, tempo-map changes, and indices beyond f64's exact integer range.
fn last_line<H: ControlHost>(clock: &BeatClock<H>, ratio: (u32, u32), sample: u64) -> u64 {
    let (mut low, mut high) = (0u64, u64::MAX);
    while low < high {
        let middle = low + (high - low) / 2 + (high - low) % 2;
        if sample_for_line(clock, ratio, middle) <= sample {
            low = middle;
        } else {
            high = middle - 1;
        }
    }
    low
}
