use std::sync::{Arc, Mutex};

use acacia_ecs::Resource;

use super::DspClock;

const DEFAULT_BPM: f64 = 120.0;
const DEFAULT_BEATS_PER_BAR: u8 = 4;
const DEFAULT_BEAT_UNIT: u8 = 4;

#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct TempoSegment {
    pub start_beat: f64,
    pub bpm: f64,
}

impl TempoSegment {
    pub fn new(start_beat: f64, bpm: f64) -> Self {
        assert!(start_beat.is_finite() && start_beat >= 0.0);
        assert_valid_bpm(bpm);
        Self { start_beat, bpm }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct TempoMap {
    segments: Vec<TempoSegment>,
}

impl TempoMap {
    pub fn new(bpm: f64) -> Self {
        Self {
            segments: vec![TempoSegment::new(0.0, bpm)],
        }
    }

    pub fn from_segments(mut segments: Vec<TempoSegment>) -> Self {
        assert!(!segments.is_empty());
        segments.sort_by(|left, right| left.start_beat.total_cmp(&right.start_beat));
        for segment in &segments {
            assert!(segment.start_beat.is_finite() && segment.start_beat >= 0.0);
            assert_valid_bpm(segment.bpm);
        }
        assert!(segments[0].start_beat <= 0.0);
        for pair in segments.windows(2) {
            assert!(pair[0].start_beat < pair[1].start_beat);
        }
        Self { segments }
    }

    pub fn segments(&self) -> &[TempoSegment] {
        &self.segments
    }

    fn bpm_at(&self, beat: f64) -> f64 {
        let mut bpm = self.segments[0].bpm;
        for segment in &self.segments[1..] {
            if segment.start_beat > beat {
                break;
            }
            bpm = segment.bpm;
        }
        bpm
    }

    fn set_bpm_at(&mut self, beat: f64, bpm: f64) {
        assert_valid_bpm(bpm);
        match self
            .segments
            .binary_search_by(|segment| segment.start_beat.total_cmp(&beat))
        {
            Ok(index) => self.segments[index].bpm = bpm,
            Err(index) => self.segments.insert(index, TempoSegment { start_beat: beat, bpm }),
        }
    }
}

impl Default for TempoMap {
    fn default() -> Self {
        Self::new(DEFAULT_BPM)
    }
}

#[derive(Debug)]
pub(super) struct SharedMusicalSchedule {
    pub(super) tempo_map: TempoMap,
    pub(super) deadlines: super::deadline::Deadlines,
    pub(super) beats_per_bar: u8,
    pub(super) beat_unit: u8,
    pub(super) ticks_per_quarter_note: u16,
    pub(super) origin_sample: u64,
    pub(super) sample_rate: u32,
}

impl SharedMusicalSchedule {
    pub(super) fn snapshot_clock(&self, clock: Arc<DspClock>) -> BeatClock {
        BeatClock::unregistered(
            clock,
            self.tempo_map.clone(),
            self.beats_per_bar,
            self.beat_unit,
            self.ticks_per_quarter_note,
            self.origin_sample,
            self.sample_rate,
            Vec::new(),
        )
    }
}

#[derive(Debug)]
pub struct BeatClock {
    tempo_map: TempoMap,
    pub(super) shared: Arc<Mutex<SharedMusicalSchedule>>,
    beats_per_bar: u8,
    beat_unit: u8,
    ticks_per_quarter_note: u16,
    origin_sample: u64,
    sample_rate: u32,
    clock: Arc<DspClock>,
    subdivisions: Vec<super::Quantization>,
}

impl BeatClock {
    #[allow(clippy::too_many_arguments)]
    pub(super) fn unregistered(
        clock: Arc<DspClock>,
        tempo_map: TempoMap,
        beats_per_bar: u8,
        beat_unit: u8,
        ticks_per_quarter_note: u16,
        origin_sample: u64,
        sample_rate: u32,
        subdivisions: Vec<super::Quantization>,
    ) -> Self {
        let shared = Arc::new(Mutex::new(SharedMusicalSchedule {
            tempo_map: tempo_map.clone(),
            deadlines: Default::default(),
            beats_per_bar,
            beat_unit,
            ticks_per_quarter_note,
            origin_sample,
            sample_rate,
        }));
        Self {
            tempo_map,
            shared,
            beats_per_bar,
            beat_unit,
            ticks_per_quarter_note,
            origin_sample,
            sample_rate,
            clock,
            subdivisions,
        }
    }

    pub fn new(clock: Arc<DspClock>) -> Self {
        let origin_sample = clock.current_samples();
        let sample_rate = clock.sample_rate();
        assert!(sample_rate > 0);
        let beat_clock = Self::unregistered(
            clock,
            TempoMap::default(),
            DEFAULT_BEATS_PER_BAR,
            DEFAULT_BEAT_UNIT,
            480,
            origin_sample,
            sample_rate,
            Vec::new(),
        );
        beat_clock
            .clock
            .set_musical_schedule(Arc::downgrade(&beat_clock.shared));
        beat_clock
    }

    pub fn with_tempo_map(clock: Arc<DspClock>, tempo_map: TempoMap) -> Self {
        let origin_sample = clock.current_samples();
        let sample_rate = clock.sample_rate();
        assert!(sample_rate > 0);
        let beat_clock = Self::unregistered(
            clock,
            tempo_map,
            DEFAULT_BEATS_PER_BAR,
            DEFAULT_BEAT_UNIT,
            480,
            origin_sample,
            sample_rate,
            Vec::new(),
        );
        beat_clock
            .clock
            .set_musical_schedule(Arc::downgrade(&beat_clock.shared));
        beat_clock
    }

    pub fn bpm(&self) -> f64 {
        self.tempo_map.bpm_at(self.beat())
    }

    pub fn signature(&self) -> (u8, u8) {
        (self.beats_per_bar, self.beat_unit)
    }

    pub fn tempo_map(&self) -> &TempoMap {
        &self.tempo_map
    }

    /// Resolution of `Quantization::NextTick`, independent of the meter's pulse.
    pub fn ticks_per_quarter_note(&self) -> u16 {
        self.ticks_per_quarter_note
    }

    /// Select a nonzero tick resolution (default 480). Changes affect future
    /// quantization calls; already resolved DSP samples stay fixed. Dense ticks
    /// that share an output sample coalesce onto that sample.
    pub fn set_ticks_per_quarter_note(&mut self, ticks: u16) -> Result<(), acacia_audio_core::AudioError> {
        if ticks == 0 {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "ticks_per_quarter_note",
                reason: "must be nonzero",
            });
        }
        self.ticks_per_quarter_note = ticks;
        self.shared
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .ticks_per_quarter_note = ticks;
        Ok(())
    }

    pub fn origin_sample(&self) -> u64 {
        self.origin_sample
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn beat(&self) -> f64 {
        self.beat_for_sample(self.clock.current_samples())
    }

    pub fn bar(&self) -> u32 {
        let whole_beat = self.whole_beat_for_sample(self.clock.current_samples());
        let bar = whole_beat / u64::from(self.beats_per_bar) + 1;
        u32::try_from(bar).unwrap_or(u32::MAX)
    }

    pub fn beat_in_bar(&self) -> u8 {
        let whole_beat = self.whole_beat_for_sample(self.clock.current_samples());
        (whole_beat % u64::from(self.beats_per_bar)) as u8
    }

    /// Apply tempo at the current beat. A full command queue leaves both the
    /// tempo map and all retained musical deadlines unchanged.
    pub fn set_bpm(&mut self, bpm: f64) -> Result<(), acacia_audio_core::AudioError> {
        if !bpm.is_finite() || bpm <= 0.0 {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "bpm",
                reason: "must be positive and finite",
            });
        }
        if bpm > f64::from(self.sample_rate) * 30.0 {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "bpm",
                reason: "a half-beat must span at least one output sample",
            });
        }
        let mut updated = self.clone();
        updated.tempo_map.set_bpm_at(self.beat(), bpm);
        let mut shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        shared.deadlines.publish(&updated)?;
        shared.tempo_map = updated.tempo_map.clone();
        self.tempo_map = updated.tempo_map;
        Ok(())
    }

    pub fn set_signature(&mut self, numerator: u8, denominator: u8) {
        assert!(numerator > 0);
        assert!(denominator > 0);
        self.beats_per_bar = numerator;
        self.beat_unit = denominator;
        let mut shared = self.shared.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        shared.beats_per_bar = numerator;
        shared.beat_unit = denominator;
    }

    /// Subscribed musical grids, ordered by quantization kind and value.
    pub fn subdivisions(&self) -> &[super::Quantization] {
        &self.subdivisions
    }

    /// Follow the same origin-anchored grid as `quantize`. Tempo, meter and
    /// tick-resolution edits affect future notices. Duplicate selections stay once.
    pub fn subscribe_subdivision(
        &mut self,
        quantization: super::Quantization,
    ) -> Result<(), acacia_audio_core::AudioError> {
        use super::Quantization;
        if matches!(
            quantization,
            Quantization::Immediate | Quantization::NextBeatMultiple(0) | Quantization::NextNoteDivision(0)
        ) {
            return Err(acacia_audio_core::AudioError::InvalidParameter {
                name: "subdivision",
                reason: "requires a nonzero musical grid",
            });
        }
        if let Err(index) = self.subdivisions.binary_search(&quantization) {
            self.subdivisions.insert(index, quantization);
        }
        Ok(())
    }

    pub fn unsubscribe_subdivision(&mut self, quantization: super::Quantization) {
        if let Ok(index) = self.subdivisions.binary_search(&quantization) {
            self.subdivisions.remove(index);
        }
    }

    pub fn sample_for_beat(&self, beat: f64) -> u64 {
        let offset = self.sample_offset_for_beat(beat.max(0.0));
        self.origin_sample.saturating_add(floor_sample(absorb_rounding(offset)))
    }

    pub fn beat_for_sample(&self, sample: u64) -> f64 {
        if sample <= self.origin_sample {
            return 0.0;
        }
        let offset = sample.saturating_sub(self.origin_sample) as f64;
        let mut elapsed = 0.0;

        for (index, segment) in self.tempo_map.segments.iter().enumerate() {
            let Some(next) = self.tempo_map.segments.get(index + 1) else {
                let beat = segment.start_beat + samples_to_beats(offset - elapsed, segment.bpm, self.sample_rate);
                return self.canonical_beat_for_sample(sample, beat);
            };
            let segment_samples = beats_to_samples(next.start_beat - segment.start_beat, segment.bpm, self.sample_rate);
            if offset <= elapsed + segment_samples {
                let beat = segment.start_beat + samples_to_beats(offset - elapsed, segment.bpm, self.sample_rate);
                return self.canonical_beat_for_sample(sample, beat);
            }
            elapsed += segment_samples;
        }

        0.0
    }

    pub(crate) fn whole_beat_for_sample(&self, sample: u64) -> u64 {
        let beat = self.beat_for_sample(sample);
        let mut whole = beat.floor().max(0.0) as u64;
        while whole < u64::MAX && self.sample_for_beat((whole + 1) as f64) <= sample {
            whole += 1;
        }
        while whole > 0 && self.sample_for_beat(whole as f64) > sample {
            whole -= 1;
        }
        whole
    }

    fn sample_offset_for_beat(&self, beat: f64) -> f64 {
        let mut samples = 0.0;
        for (index, segment) in self.tempo_map.segments.iter().enumerate() {
            if beat <= segment.start_beat {
                break;
            }
            let next_start = self.tempo_map.segments.get(index + 1).map(|next| next.start_beat);
            let end_beat = next_start.map_or(beat, |start| start.min(beat));
            samples += beats_to_samples(end_beat - segment.start_beat, segment.bpm, self.sample_rate);
            if next_start.is_none_or(|start| beat <= start) {
                break;
            }
        }
        samples
    }

    fn canonical_beat_for_sample(&self, sample: u64, mut beat: f64) -> f64 {
        let whole_beat = beat.round().max(0.0);
        if self.sample_for_beat(whole_beat) == sample {
            return whole_beat;
        }
        for segment in self.tempo_map.segments() {
            if self.sample_for_beat(segment.start_beat) == sample {
                return segment.start_beat;
            }
        }
        // Re-evaluating the algebraic inverse can land a few ULPs below the
        // integer sample because each tempo segment is accumulated again.
        for _ in 0..32 {
            match self.sample_for_beat(beat).cmp(&sample) {
                std::cmp::Ordering::Less => beat = beat.next_up(),
                std::cmp::Ordering::Greater => beat = beat.next_down(),
                std::cmp::Ordering::Equal => return beat,
            }
        }
        beat
    }
}

// A cloned clock is an independent musical clock. It does not publish tempo
// changes to deadlines belonging to the original.
impl Clone for BeatClock {
    fn clone(&self) -> Self {
        Self::unregistered(
            Arc::clone(&self.clock),
            self.tempo_map.clone(),
            self.beats_per_bar,
            self.beat_unit,
            self.ticks_per_quarter_note,
            self.origin_sample,
            self.sample_rate,
            self.subdivisions.clone(),
        )
    }
}

impl Resource for BeatClock {}

fn assert_valid_bpm(bpm: f64) {
    assert!(bpm.is_finite() && bpm > 0.0);
}

fn beats_to_samples(beats: f64, bpm: f64, sample_rate: u32) -> f64 {
    beats * f64::from(sample_rate) * 60.0 / bpm
}

fn samples_to_beats(samples: f64, bpm: f64, sample_rate: u32) -> f64 {
    samples * bpm / (f64::from(sample_rate) * 60.0)
}

/// A sample offset converted from a beat, with the conversion's rounding
/// error taken off. The beat is itself rounded, and scaling it by the sample
/// rate and one tempo rounds three times more, at most half an ULP each. So a
/// beat on an exact sample can come out up to two ULPs below it, which
/// flooring would turn into the sample before.
fn absorb_rounding(offset: f64) -> f64 {
    let above = offset.ceil();
    if above - offset <= offset * 2.0 * f64::EPSILON {
        above
    } else {
        offset
    }
}

pub fn floor_sample(sample: f64) -> u64 {
    sample.floor() as u64
}

pub trait BeatClockInternal: Sized {
    fn clock_sample(&self) -> u64;

    fn uses_clock(&self, clock: &Arc<DspClock>) -> bool;
}

impl BeatClockInternal for BeatClock {
    fn clock_sample(&self) -> u64 {
        self.clock.current_samples()
    }

    fn uses_clock(&self, clock: &Arc<DspClock>) -> bool {
        Arc::ptr_eq(&self.clock, clock)
    }
}

#[cfg(test)]
#[path = "../tests/clock/beat_clock.rs"]
mod tests;
