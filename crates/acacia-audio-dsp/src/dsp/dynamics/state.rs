use super::*;

impl Compressor {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize {
        (
            self.values,
            self.sample_rate,
            [
                self.envelope,
                self.attack_coefficient,
                self.release_coefficient,
            ],
        )
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let (values, sample_rate, [envelope, attack, release]): ([f32; 5], u32, [f32; 3]) =
            snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || !envelope.is_finite()
            || envelope < 0.0
            || ![attack, release]
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.values = values;
        self.sample_rate = sample_rate;
        self.envelope = envelope;
        self.attack_coefficient = attack;
        self.release_coefficient = release;
        Ok(())
    }
}

impl Gate {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize {
        (
            self.values,
            self.sample_rate,
            [self.gain, self.attack_coefficient, self.release_coefficient],
            self.hold_frames,
            self.hold_remaining,
        )
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let (values, sample_rate, [gain, attack, release], hold_frames, hold_remaining): (
            [f32; 4],
            u32,
            [f32; 3],
            usize,
            usize,
        ) = snapshot::read(self.kind(), input)?;
        if !snapshot::parameters(&values, Self::PARAMS)
            || ![gain, attack, release]
                .iter()
                .all(|value| (0.0..=1.0).contains(value))
            || hold_remaining > hold_frames
            || hold_frames != frames_for_ms(values[Self::HOLD_MS], sample_rate)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.values = values;
        self.sample_rate = sample_rate;
        self.gain = gain;
        self.attack_coefficient = attack;
        self.release_coefficient = release;
        self.hold_frames = hold_frames;
        self.hold_remaining = hold_remaining;
        Ok(())
    }
}

#[derive(serde::Serialize, serde::Deserialize)]
struct LimiterState<B> {
    values: [f32; 3],
    sample_rate: u32,
    channels: usize,
    capacity: usize,
    lines: B,
    peaks: B,
    write: usize,
    lookahead_frames: usize,
    release_coefficient: f32,
    gain: f32,
}

impl Limiter {
    pub(super) fn snapshot_state(&self) -> impl serde::Serialize + '_ {
        LimiterState {
            values: self.values,
            sample_rate: self.sample_rate,
            channels: self.channels,
            capacity: self.capacity,
            lines: self.lines.as_ref(),
            peaks: self.peaks.as_ref(),
            write: self.write,
            lookahead_frames: self.lookahead_frames,
            release_coefficient: self.release_coefficient,
            gain: self.gain,
        }
    }

    pub(super) fn restore_state(&mut self, input: &[u8]) -> Result<(), DspSnapshotError> {
        let mut reader = snapshot::Reader::new(self.kind(), input)?;
        let state = LimiterState {
            values: reader.read()?,
            sample_rate: reader.read()?,
            channels: reader.read()?,
            capacity: reader.read()?,
            lines: reader.samples(self.lines.len())?,
            peaks: reader.samples(self.peaks.len())?,
            write: reader.read()?,
            lookahead_frames: reader.read()?,
            release_coefficient: reader.read()?,
            gain: reader.read()?,
        };
        reader.finish()?;
        if !snapshot::parameters(&state.values, Self::PARAMS)
            || state.channels != self.channels
            || state.capacity != self.capacity
            || state.write >= state.capacity
            || state.lookahead_frames
                != frames_for_ms(state.values[Self::LOOKAHEAD_MS], state.sample_rate)
                    .min(state.capacity - 1)
            || !(0.0..=1.0).contains(&state.release_coefficient)
            || !(0.0..=1.0).contains(&state.gain)
            || !state.peaks.iter().all(|value| value >= 0.0)
        {
            return Err(DspSnapshotError::InvalidState);
        }
        self.values = state.values;
        self.sample_rate = state.sample_rate;
        state.lines.copy_to(&mut self.lines);
        state.peaks.copy_to(&mut self.peaks);
        self.write = state.write;
        self.lookahead_frames = state.lookahead_frames;
        self.release_coefficient = state.release_coefficient;
        self.gain = state.gain;
        Ok(())
    }
}
