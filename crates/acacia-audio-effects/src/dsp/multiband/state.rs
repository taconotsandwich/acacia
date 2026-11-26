use super::crossover::CrossoverState;
use super::*;

#[derive(serde::Serialize)]
struct MultibandState<S, B> {
    values: [f32; 24],
    effective: [f32; 24],
    ramp_remaining: usize,
    started: bool,
    sample_rate: u32,
    channels: usize,
    sidechain: Option<acacia_audio_core::BusId>,
    lookahead: lookahead::State<B>,
    crossovers: [CrossoverState<S>; 6],
    envelopes: [f32; 3],
    attack: [f32; 3],
    release: [f32; 3],
}

impl MultibandDynamics {
    /// A band that was never used leaves no trace, so such an effect writes
    /// the three-band layout, and that layout restores with the band at rest.
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        let base = MultibandState {
            values: self.values,
            effective: self.effective,
            ramp_remaining: self.ramp_remaining,
            started: self.started,
            sample_rate: self.sample_rate,
            channels: self.channels,
            sidechain: self.sidechain,
            lookahead: self.lookahead.state(),
            crossovers: [
                self.lower.snapshot_state(),
                self.upper.snapshot_state(),
                self.low_phase.snapshot_state(),
                self.detector_lower.snapshot_state(),
                self.detector_upper.snapshot_state(),
                self.detector_low_phase.snapshot_state(),
            ],
            envelopes: self.envelopes,
            attack: self.attack,
            release: self.release,
        };
        let top = (!self.top.is_pristine()).then(|| {
            let (lines, peaks) = self.lookahead.top_state();
            self.top.snapshot_state(lines, peaks)
        });
        (base, snapshot::Trailer(top))
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let values: [f32; 24] = reader.read()?;
        let effective = reader.read()?;
        let ramp_remaining = reader.read()?;
        let started = reader.read()?;
        let sample_rate = reader.read()?;
        let channels = reader.read()?;
        let sidechain: Option<acacia_audio_core::BusId> = reader.read()?;
        let lookahead = self.lookahead.read_state(
            &mut reader,
            values[Self::LOOKAHEAD_MS],
            sample_rate,
            sidechain.is_some(),
        )?;
        let saved = MultibandState::<Vec<[f32; 6]>, _> {
            values,
            effective,
            ramp_remaining,
            started,
            sample_rate,
            channels,
            sidechain,
            lookahead,
            crossovers: reader.read()?,
            envelopes: reader.read()?,
            attack: reader.read()?,
            release: reader.read()?,
        };
        let top = if reader.remaining().is_empty() {
            None
        } else {
            let (lines, peaks) = self.lookahead.top_sizes();
            Some(TopBand::read_state(
                &mut reader,
                lines,
                peaks,
                self.lookahead.capacity(),
                saved.ramp_remaining > 0,
            )?)
        };
        reader.finish()?;
        let three_bands = &Self::PARAMS[..FIRST_TOP_PARAM];
        if !snapshot::parameters(&saved.values, three_bands)
            || !snapshot::parameters(&saved.effective, three_bands)
            || saved.ramp_remaining > super::super::frames_for_ms(5.0, saved.sample_rate).max(1)
            || (saved.ramp_remaining > 0 && !saved.started)
            || saved.effective[Self::LOOKAHEAD_MS] != saved.values[Self::LOOKAHEAD_MS]
            || (saved.ramp_remaining == 0 && saved.effective != saved.values)
            || !saved
                .envelopes
                .iter()
                .all(|value| value.is_finite() && *value >= 0.0)
            || !saved
                .attack
                .iter()
                .chain(&saved.release)
                .all(|value| (0.0..=1.0).contains(value))
        {
            return Err(DspSnapshotError::InvalidState);
        }
        let [
            lower,
            upper,
            low_phase,
            detector_lower,
            detector_upper,
            detector_low_phase,
        ] = saved.crossovers;
        let lower = Crossover::from_snapshot_state(lower)?;
        let upper = Crossover::from_snapshot_state(upper)?;
        let low_phase = Crossover::from_snapshot_state(low_phase)?;
        let detector_lower = Crossover::from_snapshot_state(detector_lower)?;
        let detector_upper = Crossover::from_snapshot_state(detector_upper)?;
        let detector_low_phase = Crossover::from_snapshot_state(detector_low_phase)?;
        let high = saved.effective[0].max(saved.effective[1]);
        let top = top
            .map(|state| TopBand::from_state(state, high, saved.sample_rate))
            .transpose()?;
        self.lookahead.restore(saved.lookahead);
        match top {
            Some((band, lines, peaks)) => {
                self.top = band;
                self.lookahead.restore_top(lines, peaks);
            }
            None => {
                self.top = TopBand::new(saved.sample_rate);
                self.top.recompute(high, saved.sample_rate);
                self.lookahead.reset_top();
            }
        }
        self.values = saved.values;
        self.effective = saved.effective;
        self.ramp_remaining = saved.ramp_remaining;
        self.started = saved.started;
        self.sample_rate = saved.sample_rate;
        self.channels = saved.channels;
        self.lower = lower;
        self.upper = upper;
        self.low_phase = low_phase;
        self.detector_lower = detector_lower;
        self.detector_upper = detector_upper;
        self.detector_low_phase = detector_low_phase;
        self.sidechain = saved.sidechain;
        self.envelopes = saved.envelopes;
        self.attack = saved.attack;
        self.release = saved.release;
        Ok(())
    }
}
